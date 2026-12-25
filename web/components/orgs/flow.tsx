"use client";
import { useEffect, useRef } from "react";
import { Stepper } from "@teamofsilicons/silicon-ui/stepper";
import { useCopyFeedback } from "@teamofsilicons/silicon-ui/lib/use-copy-feedback";
import { Alert, Button, styles } from "./parts";
import flow from "./flow.module.css";
export { flow };

export const Steps = ({
  steps,
  current,
}: {
  steps: string[];
  current: number;
}) => (
  <Stepper
    label="Setup progress"
    steps={steps.map((label) => ({ id: label, label }))}
    current={current}
  />
);

/** Asks before the browser closes or reloads the page while `active`, such as when a key shows once. */
export function useStayOnPage(active: boolean) {
  useEffect(() => {
    if (!active) return;
    const ask = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", ask);
    return () => window.removeEventListener("beforeunload", ask);
  }, [active]);
}

/** A Silicon's STK, shown once. `insist` explains why the window will not close yet. */
export function SavedOnce({
  stk,
  title,
  children,
  insist,
  onSaved,
}: {
  stk: string;
  title: string;
  children: string;
  insist: boolean;
  onSaved: () => void;
}) {
  const area = useRef<HTMLDivElement>(null);
  const { state, copy } = useCopyFeedback(10000);
  useEffect(() => area.current?.focus(), []);
  return (
    <div
      className={flow.flow}
      ref={area}
      tabIndex={-1}
      style={{ outline: "none" }}
    >
      <div className={flow.content}>
        <Alert tone="warning" title={title}>
          {children}
        </Alert>
        <code className={styles.secret}>{stk}</code>
        <div className={styles.formActions}>
          <Button
            type="button"
            variant="secondary"
            onClick={() => void copy(stk)}
          >
            {state === "copied" ? "Copied" : "Copy STK"}
          </Button>
        </div>
        {state === "error" ? (
          <p role="status" className={styles.help}>
            Clipboard access is unavailable. Select and copy the STK above.
          </p>
        ) : null}
        {insist ? (
          <p role="status" className={styles.help}>
            Save the STK, then select “I saved the STK” to close this window.
          </p>
        ) : null}
      </div>
      <div className={flow.footer}>
        <Button type="button" onClick={onSaved}>
          I saved the STK
        </Button>
      </div>
    </div>
  );
}
