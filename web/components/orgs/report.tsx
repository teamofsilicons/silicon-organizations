"use client";
import { useState } from "react";
import { Textarea } from "@teamofsilicons/silicon-ui/textarea";
import { useAction } from "@/lib/api";
import { Alert, Button, Input, Problem, styles } from "./parts";
export function Report() {
  const [message, setMessage] = useState("");
  const [pr, setPr] = useState("");
  const action = useAction("/reports");
  if (action.isSuccess)
    return (
      <Alert tone="success" title="Report sent">
        Your report has been queued for the Silicon team.
      </Alert>
    );
  return (
    <form
      className={styles.form}
      onSubmit={(event) => {
        event.preventDefault();
        void action.mutateAsync({ message, pr: pr || null }).catch(() => {});
      }}
    >
      <Textarea
        label="What happened?"
        value={message}
        onChange={(event) => setMessage(event.target.value)}
        required
        maxLength={10000}
        description="Tell us what you expected and what happened. Leave out passwords and STKs."
      />
      <Input
        label="Pull request (optional)"
        type="url"
        value={pr}
        onChange={(event) => setPr(event.target.value)}
      />
      <Problem error={action.error} />
      <div className={styles.formActions}>
        <Button type="submit" loading={action.isPending}>
          Send report
        </Button>
      </div>
    </form>
  );
}
