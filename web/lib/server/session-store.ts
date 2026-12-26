/**
 * Where sign-ins are kept: sealed rows that change only when nobody else changed them first. DynamoDB on Vercel, which
 * has no lasting disk, with the same table layout and settings as the other Silicon sites; SQLite on a single host.
 */
import { chmodSync, mkdirSync } from "node:fs";
import { join } from "node:path";
import {
  DynamoDBClient,
  GetItemCommand,
  PutItemCommand,
} from "@aws-sdk/client-dynamodb";
import { awsCredentialsProvider } from "@vercel/oidc-aws-credentials-provider";
import { appId } from "./config";

export type Row = { version: number; payload: string };
export interface SessionStore {
  read(id: string): Promise<Row | null>;
  /** `previous` is the version being replaced, or null to create. False when someone else was first. */
  write(
    id: string,
    previous: number | null,
    payload: string,
    expires: number,
  ): Promise<boolean>;
}

export function dynamoStore(table: string, region: string): SessionStore {
  const roleArn = process.env.REFRESH_STATE_ROLE_ARN;
  const client = new DynamoDBClient({
    region,
    maxAttempts: 3,
    requestHandler: { connectionTimeout: 3000, requestTimeout: 5000 },
    ...(roleArn ? { credentials: awsCredentialsProvider({ roleArn }) } : {}),
  });
  const key = (id: string) => ({ S: `${appId}#session#${id}` });
  return {
    async read(id) {
      const { Item: row } = await client.send(
        new GetItemCommand({
          TableName: table,
          Key: { pk: key(id) },
          ConsistentRead: true,
        }),
      );
      return row && Number(row.expires?.N) * 1000 > Date.now()
        ? { version: Number(row.version?.N), payload: row.payload!.S! }
        : null;
    },
    async write(id, previous, payload, expires) {
      try {
        await client.send(
          new PutItemCommand({
            TableName: table,
            Item: {
              pk: key(id),
              version: { N: String((previous ?? -1) + 1) },
              payload: { S: payload },
              expires: { N: String(Math.ceil(expires / 1000)) },
            },
            ...(previous === null
              ? { ConditionExpression: "attribute_not_exists(pk)" }
              : {
                  ConditionExpression: "#version = :previous",
                  ExpressionAttributeNames: { "#version": "version" },
                  ExpressionAttributeValues: {
                    ":previous": { N: String(previous) },
                  },
                }),
          }),
        );
        return true;
      } catch (error) {
        if ((error as Error).name === "ConditionalCheckFailedException")
          return false;
        throw error;
      }
    },
  };
}

/** SQLite puts the processes of one host in order by itself. */
export async function fileStore(directory: string): Promise<SessionStore> {
  const { DatabaseSync } = await import("node:sqlite");
  mkdirSync(directory, { recursive: true, mode: 0o700 });
  const path = join(directory, "sessions.sqlite");
  const db = new DatabaseSync(path);
  chmodSync(path, 0o600);
  db.exec(
    "PRAGMA busy_timeout=5000; PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS sessions (id TEXT PRIMARY KEY, version INTEGER NOT NULL, payload TEXT NOT NULL, expires INTEGER NOT NULL)",
  );
  db.prepare("DELETE FROM sessions WHERE expires <= ?").run(Date.now());
  return {
    async read(id) {
      const row = db
        .prepare(
          "SELECT version, payload FROM sessions WHERE id = ? AND expires > ?",
        )
        .get(id, Date.now());
      return row
        ? { version: Number(row.version), payload: String(row.payload) }
        : null;
    },
    async write(id, previous, payload, expires) {
      const result =
        previous === null
          ? db
              .prepare("INSERT OR IGNORE INTO sessions VALUES (?, 0, ?, ?)")
              .run(id, payload, expires)
          : db
              .prepare(
                "UPDATE sessions SET version = version + 1, payload = ?, expires = ? WHERE id = ? AND version = ?",
              )
              .run(payload, expires, id, previous);
      return result.changes === 1;
    },
  };
}

export const sessionDirectory = () =>
  process.env.ORGANIZATIONS_SESSION_DIR || join(process.cwd(), ".sessions");
let store: Promise<SessionStore> | undefined;
export function sessionStore(): Promise<SessionStore> {
  store ??= (async () => {
    const { REFRESH_STATE_TABLE: table, REFRESH_STATE_REGION: region } =
      process.env;
    if (table && region) return dynamoStore(table, region);
    if (process.env.VERCEL)
      throw new Error(
        "Set REFRESH_STATE_TABLE and REFRESH_STATE_REGION: Vercel keeps no files between requests.",
      );
    return fileStore(sessionDirectory());
  })().catch((error) => {
    store = undefined;
    throw error;
  });
  return store;
}
