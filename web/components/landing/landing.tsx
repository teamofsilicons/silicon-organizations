/* eslint-disable @next/next/no-img-element -- the print picks its size from srcset; next/image would add script. */
import { Fragment, type CSSProperties } from "react";
import small from "@/assets/landing/organization-1200.webp";
import large from "@/assets/landing/organization-2400.webp";
import { Cursors, IdentityCard, TeamOfSilicons } from "./art";
import { ReadingProgress } from "./reading-progress";
import { SiteNav } from "./site-nav";
import hero from "./hero.module.css";
import styles from "./reading.module.css";

const notices: Record<string, string> = {
  expired: "That sign-in expired. Log in again to continue.",
  cancelled: "Sign-in was cancelled. You can try again when you are ready.",
  missing: "Accounts did not return a sign-in code. Please log in again.",
  failed: "Sign-in could not be completed. Please try again.",
  unavailable: "Sign-in is temporarily unavailable. Please try again shortly.",
};

/** Separate words for color only. Real spaces preserve selection, wrapping and copy/paste. */
function Words({ children }: { children: string }) {
  return children.split(" ").map((word, index) => (
    <Fragment key={index}>
      {index > 0 && " "}
      <span data-word="">{word}</span>
    </Fragment>
  ));
}

/** "/" for a browser without a session, drawn by the server. It follows Silicon Accounts' landing page. */
export function Landing({ reason }: { reason?: string }) {
  const notice =
    reason && Object.hasOwn(notices, reason) ? notices[reason] : null;
  return (
    <div className={styles.page}>
      {/* Lets the CSS hold back text that only script reveals. */}
      <script
        dangerouslySetInnerHTML={{
          __html: "document.documentElement.dataset.js=''",
        }}
      />
      <a className="skip-link" href="#main">
        Skip to content
      </a>
      <SiteNav current="/" />
      {notice ? (
        <p className={styles.notice} role="alert">
          {notice}
        </p>
      ) : null}
      <ReadingProgress>
        <div className={styles.story}>
          <p>
            The organizations we build today have{" "}
            <span className={styles.blue}>agents</span> working beside{" "}
            <span className={styles.pair}>
              humans
              <Cursors />,
            </span>{" "}
            and both need a place to belong.{" "}
            <Words>
              Carbons and Silicons do their best work together when everyone can
              see who is on the team, who leads it and who can say
            </Words>{" "}
            <span className={styles.pair}>
              <Words>yes to what.</Words>
            </span>
          </p>
          <p>
            <span data-word="" className={styles.blue}>
              Silicon Organizations
            </span>{" "}
            <Words>is where your organization lives in the Silicon</Words>{" "}
            <span data-word="" className={styles.pair}>
              Ecosystem
              <TeamOfSilicons />.
            </span>{" "}
            <Words>Give every member a work</Words>{" "}
            <span data-word="" className={styles.pair}>
              identity
              <IdentityCard />,
            </span>{" "}
            <Words>
              gather them into teams, share ownership with people you trust and
              decide which apps everyone can use at work.
            </Words>
          </p>
        </div>
        <div data-portal="" className={hero.track}>
          <div className={hero.stage}>
            <svg
              className={hero.portal}
              width="100%"
              height="100%"
              aria-hidden="true"
            >
              {Array.from({ length: 8 }, (_, i) => (
                <path key={i} style={{ "--i": i } as CSSProperties} />
              ))}
            </svg>
            <section className={hero.hero}>
              <div className={hero.content}>
                <div className={hero.copy}>
                  <h1>
                    <span>One organization for</span>{" "}
                    <span>humans and agents</span>
                  </h1>
                  <p>
                    Bring Carbons and Silicons together with work accounts,
                    teams and app access, all in one place.
                  </p>
                </div>
                <div className={hero.art} data-art="">
                  <img
                    src={small.src}
                    srcSet={`${small.src} 1200w, ${large.src} 2400w`}
                    sizes="(height < 23rem) 75svh, (height < 36rem) min(107.5vw, 95svh), min(115vw, 120svh)"
                    width={2400}
                    height={960}
                    fetchPriority="low"
                    alt="A tree whose leaves are coral dots on one side and blue squares on the other, mixing where the branches meet."
                  />
                </div>
              </div>
            </section>
          </div>
        </div>
      </ReadingProgress>
    </div>
  );
}
