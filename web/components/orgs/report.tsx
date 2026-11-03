"use client";
import { useState } from "react";
import { Textarea } from "@/components/silicon-ui/textarea/textarea";
import { useAction } from "@/lib/api";
import { Input, Button, Problem, Alert } from "./parts";
export function Report() {
  const [message, setMessage] = useState("");
  const [pr, setPr] = useState("");
  const action = useAction("/reports");
  return (
    <form
      className="org-form"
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
      {action.isSuccess ? (
        <Alert tone="success" title="Report sent">
          Your report has been queued for the Silicon team.
        </Alert>
      ) : null}
      <Button type="submit" loading={action.isPending}>
        Send report
      </Button>
    </form>
  );
}
