import { Check } from "lucide-react";
import styles from "./organization-form.module.css";
export function WizardSteps({
  steps,
  current,
}: {
  steps: string[];
  current: number;
}) {
  return (
    <ol className={styles.steps} aria-label="Setup progress">
      {steps.map((label, index) => (
        <li
          key={label}
          aria-current={index === current ? "step" : undefined}
          data-complete={index < current || undefined}
        >
          <span className={styles.stepNumber} aria-hidden="true">
            {index < current ? <Check size={13} /> : index + 1}
          </span>
          <span>{label}</span>
        </li>
      ))}
    </ol>
  );
}
