use super::*;
use crate::integrations::tests::{TestServer, insert_org, serve};
use axum::extract::Query;
use axum::response::IntoResponse;
use std::sync::Mutex;
use std::time::Duration;

/// The event feed of Accounts, as docs/reference/api/webhooks.md there describes it: one receiver, the
/// newest stream has it, and what was not acknowledged comes first on the next one.
#[derive(Default)]
struct Feed {
    events: Vec<(i64, Value)>,
    /// None before the first stream, and while a reset is out.
    acked: Option<i64>,
    /// How many streams were opened. The last one has the receiver.
    streams: usize,
    /// The numbers that were sent, on all streams.
    sent: Vec<i64>,
    resets: usize,
    /// Nobody answers.
    down: bool,
    /// Acknowledgements get lost.
    lose: bool,
    lost: Vec<i64>,
}
type Shared = Arc<Mutex<Feed>>;

fn accounts(feed: &Shared) -> Router {
    let away = || StatusCode::SERVICE_UNAVAILABLE.into_response();
    let (stream, ack, list) = (feed.clone(), feed.clone(), feed.clone());
    Router::new()
        .route(
            "/v1/events/stream",
            get(move |Query(q): Query<BTreeMap<String, String>>| async move {
                assert_eq!((&*q["feed"], &*q["receiver"]), ("work_events", "organizations"));
                let mut feed = stream.lock().unwrap();
                if feed.down {
                    return away();
                }
                let latest = feed.events.last().map_or(0, |e| e.0);
                let start = feed.acked.unwrap_or(q["after"].parse().unwrap());
                let mut greeting = String::from(": connected\nretry: 5000\n\n");
                let start = if start > latest {
                    feed.acked = None;
                    feed.resets += 1;
                    greeting += &format!("event: reset\ndata: {{}}\nid: {latest}\n\n");
                    latest
                } else {
                    feed.acked = Some(start);
                    start
                };
                feed.streams += 1;
                let mine = feed.streams;
                drop(feed);
                let state = (stream.clone(), start, Some(greeting), false);
                let frames = futures_util::stream::unfold(state, move |state| async move {
                    let (feed, mut at, greeting, mut ready) = state;
                    if let Some(greeting) = greeting {
                        return Some((Ok::<_, std::io::Error>(greeting), (feed, at, None, ready)));
                    }
                    loop {
                        {
                            let mut now = feed.lock().unwrap();
                            if now.down {
                                return None;
                            }
                            if now.streams != mine {
                                if at == i64::MAX {
                                    return None;
                                }
                                let closed = "event: stream.closed\ndata: {\"message\":\"A newer stream has this receiver name.\",\"reason\":\"replaced\"}\n\n";
                                drop(now);
                                return Some((Ok(closed.into()), (feed, i64::MAX, None, ready)));
                            }
                            let next = now.events.iter().find(|e| e.0 > at).cloned();
                            let frame = match next {
                                Some((id, event)) => {
                                    at = id;
                                    now.sent.push(id);
                                    let kind = event["kind"].as_str().unwrap_or("strange");
                                    Some(format!("event: {kind}\ndata: {event}\nid: {id}\n\n"))
                                }
                                None if !ready => {
                                    ready = true;
                                    Some("event: ready\ndata: {}\n\n".into())
                                }
                                None => None,
                            };
                            drop(now);
                            if let Some(frame) = frame {
                                return Some((Ok(frame), (feed, at, None, ready)));
                            }
                        }
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                });
                ([("content-type", "text/event-stream")], axum::body::Body::from_stream(frames)).into_response()
            }),
        )
        .route(
            "/v1/events/ack",
            axum::routing::post(move |Json(body): Json<Value>| async move {
                let mut feed = ack.lock().unwrap();
                let id = body["id"].as_i64().unwrap();
                if feed.down {
                    return away();
                }
                if feed.lose {
                    feed.lost.push(id);
                    return away();
                }
                feed.acked = feed.acked.max(Some(id));
                StatusCode::NO_CONTENT.into_response()
            }),
        )
        .route(
            "/v1/internal/organizations/events",
            get(move |Query(q): Query<BTreeMap<String, i64>>| async move {
                let feed = list.lock().unwrap();
                if feed.down {
                    return away();
                }
                // Two a page, so that a reset needs more than one.
                let items: Vec<_> = feed.events.iter().filter(|e| e.0 > q["after"]).take(2).map(|e| &e.1).collect();
                Json(json!({"items":items})).into_response()
            }),
        )
}

/// Servers on a database of their own, because they all share one cursor there.
struct World {
    server: TestServer,
    feed: Shared,
    org: String,
    database: String,
}
impl World {
    async fn new(cursor: i64) -> anyhow::Result<Option<World>> {
        let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
            return Ok(None);
        };
        let name = format!("pushed_events_{}", uuid::Uuid::new_v4().simple());
        let mut admin = <sqlx::PgConnection as sqlx::Connection>::connect(&database).await?;
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&mut admin)
            .await?;
        let options: sqlx::postgres::PgConnectOptions = database.parse()?;
        let db = sqlx::postgres::PgPoolOptions::new()
            .max_connections(5)
            .connect_with(options.database(&name))
            .await?;
        crate::migrate(&db).await?;
        sqlx::query("INSERT INTO service_state VALUES('accounts_cursor',$1)")
            .bind(json!(cursor))
            .execute(&db)
            .await?;
        let org = Organization::new("events".into(), "Events".into(), None, now());
        insert_org(&db, &org).await?;
        let feed = Shared::default();
        let server = serve(db, accounts(&feed)).await?;
        Ok(Some(World {
            server,
            feed,
            org: org.org_id,
            database: name,
        }))
    }
    /// One more copy of the server. Aborting it is a crash.
    fn copy(&self) -> tokio::task::JoinHandle<()> {
        let app = App {
            stop: Arc::new(tokio::sync::watch::channel(false).0),
            ..self.server.app.clone()
        };
        tokio::spawn(async move { events(&app).await })
    }
    fn event(&self, number: i64, id: &str) -> (i64, Value) {
        (
            number,
            json!({"cursor":number,"event_id":id,"org_id":self.org,"account_uuid":"someone","actor_id":null,"app_id":null,"kind":"account.signed_in","details":{},"occurred_at":"2026-12-29T03:00:00Z"}),
        )
    }
    fn happens(&self, number: i64, id: &str) {
        let event = self.event(number, id);
        self.feed.lock().unwrap().events.push(event);
    }
    async fn until(&self, what: &str, mut done: impl FnMut(&Feed) -> bool) {
        for _ in 0..2_000 {
            if done(&self.feed.lock().unwrap()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("not within 10 seconds: {what}");
    }
    /// The events in the log, each as often as it is there.
    async fn log(&self) -> anyhow::Result<Vec<String>> {
        Ok(
            sqlx::query_scalar("SELECT substr(event_key,10) FROM audit_events ORDER BY event_key")
                .fetch_all(&self.server.app.db)
                .await?,
        )
    }
    async fn logged(&self, expected: &[&str]) -> anyhow::Result<()> {
        for _ in 0..1_000 {
            if self.log().await? == expected {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(self.log().await?, expected);
        Ok(())
    }
    async fn cursor(&self) -> i64 {
        cursor(&self.server.app)
            .await
            .map_err(|e| e.0.message)
            .unwrap()
    }
    async fn close(self) -> anyhow::Result<()> {
        self.server.app.db.close().await;
        let database = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL")?;
        let mut admin = <sqlx::PgConnection as sqlx::Connection>::connect(&database).await?;
        let drop = format!("DROP DATABASE {} WITH (FORCE)", self.database);
        sqlx::query(sqlx::AssertSqlSafe(drop))
            .execute(&mut admin)
            .await?;
        Ok(())
    }
}

#[tokio::test]
async fn a_pushed_event_is_logged_at_once_and_a_bad_one_holds_up_nothing() -> anyhow::Result<()> {
    let Some(world) = World::new(40).await? else {
        return Ok(());
    };
    // Before our cursor, so it must not come again.
    world.happens(40, "old");
    let copy = world.copy();
    world.until("the stream", |f| f.streams == 1).await;
    let started = std::time::Instant::now();
    world.happens(41, "first");
    world.logged(&["first"]).await?;
    assert!(started.elapsed() < Duration::from_millis(1500), "a poll");

    let mut bad = world.event(42, "bad");
    bad.1["account_uuid"] = Value::Null;
    let mut later = world.event(44, "later");
    later.1["org_id"] = "not-saved-yet".into();
    let events = [bad, (43, json!("?")), later, world.event(45, "good")];
    world.feed.lock().unwrap().events.extend(events);
    world.logged(&["first", "good"]).await?;
    world.until("the last one", |f| f.acked == Some(45)).await;
    assert_eq!(world.cursor().await, 45);
    let waiting: Vec<String> = sqlx::query_scalar(
        "SELECT event_id FROM accounts_event_inbox WHERE NOT processed ORDER BY cursor",
    )
    .fetch_all(&world.server.app.db)
    .await?;
    assert_eq!(waiting, ["bad", "unreadable:43", "later"]);

    // An organization can be saved after its first events.
    let org = Organization::new("not-saved-yet".into(), "Late".into(), None, now());
    insert_org(&world.server.app.db, &org).await?;
    world.logged(&["first", "good", "later"]).await?;
    assert_eq!(world.feed.lock().unwrap().sent, [41, 42, 43, 44, 45]);
    copy.abort();
    world.close().await
}

#[tokio::test]
async fn another_copy_takes_over_when_one_ends_between_saving_and_acknowledging()
-> anyhow::Result<()> {
    let Some(world) = World::new(0).await? else {
        return Ok(());
    };
    let other = world.copy();
    world.until("the other copy", |f| f.streams == 1).await;
    let receiving = world.copy();
    world.until("the receiving copy", |f| f.streams == 2).await;
    world.feed.lock().unwrap().lose = true;
    world.happens(1, "once");
    // An acknowledgement is sent after the event is saved.
    world.until("the event", |f| f.lost == [1]).await;
    receiving.abort();
    assert_eq!(world.cursor().await, 1);
    let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM accounts_event_inbox")
        .fetch_one(&world.server.app.db)
        .await?;
    assert_eq!(saved, 1);
    {
        let mut feed = world.feed.lock().unwrap();
        assert_eq!(feed.acked, Some(0));
        feed.lose = false;
    }
    world.until("the takeover", |f| f.acked == Some(1)).await;
    {
        let feed = world.feed.lock().unwrap();
        assert_eq!((feed.streams, &*feed.sent), (3, &[1, 1][..]));
    }
    world.happens(2, "next");
    world.logged(&["next", "once"]).await?;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(world.log().await?, ["next", "once"]);
    other.abort();
    world.close().await
}

#[tokio::test]
async fn events_wait_while_accounts_or_every_copy_is_away() -> anyhow::Result<()> {
    let Some(world) = World::new(0).await? else {
        return Ok(());
    };
    let copy = world.copy();
    world.until("the stream", |f| f.streams == 1).await;
    world.feed.lock().unwrap().down = true;
    world.happens(1, "during the outage");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(world.log().await?.is_empty());
    world.feed.lock().unwrap().down = false;
    world.logged(&["during the outage"]).await?;
    world.until("it", |f| f.acked == Some(1)).await;

    copy.abort();
    let _ = copy.await;
    for number in 2..=300 {
        world.happens(number, &format!("piled up {number:03}"));
    }
    let copy = world.copy();
    world.until("all of them", |f| f.acked == Some(300)).await;
    let mut expected: Vec<_> = (2..=300).map(|n| format!("piled up {n:03}")).collect();
    expected.insert(0, "during the outage".into());
    world
        .logged(&expected.iter().map(String::as_str).collect::<Vec<_>>())
        .await?;
    copy.abort();
    world.close().await
}

/// Accounts went back to a backup: it lost events that we have, and gave their numbers to others.
#[tokio::test]
async fn after_a_reset_everything_is_read_again() -> anyhow::Result<()> {
    let Some(world) = World::new(0).await? else {
        return Ok(());
    };
    for (number, id) in [(1, "a"), (2, "b"), (3, "gone"), (4, "gone too")] {
        world.happens(number, id);
    }
    let copy = world.copy();
    world.until("all four", |f| f.acked == Some(4)).await;
    world.logged(&["a", "b", "gone", "gone too"]).await?;
    copy.abort();
    let _ = copy.await;

    world.feed.lock().unwrap().events.truncate(2);
    world.happens(3, "new");
    let copy = world.copy();
    world.until("the reset", |f| f.acked == Some(3)).await;
    assert_eq!(world.cursor().await, 3);
    world.happens(4, "newer");
    let all = ["a", "b", "gone", "gone too", "new", "newer"];
    world.logged(&all).await?;
    world.until("the next one", |f| f.acked == Some(4)).await;
    assert_eq!(world.feed.lock().unwrap().resets, 1);
    copy.abort();
    world.close().await
}
