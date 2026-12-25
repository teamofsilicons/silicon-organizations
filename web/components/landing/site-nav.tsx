import { Menu } from "lucide-react";
import { ButtonLink } from "@teamofsilicons/silicon-ui/button-link";
import { Mark } from "@/components/mark";
import { homeHref } from "@/lib/navigation";
import styles from "./site-nav.module.css";

const create = "/auth/start?return_to=%2F%3Fcreate%3D1";
const links = [
  { href: "/", label: "Organizations" },
  { href: "/docs", label: "Docs" },
  { href: "https://developers.teamofsilicons.com", label: "Developers" },
  { href: "https://accounts.teamofsilicons.com", label: "Accounts" },
];

function Links({ current }: { current?: string }) {
  return links.map(({ href, label }) => (
    <a
      key={href}
      href={href}
      className={styles.item}
      data-sq="surface"
      aria-current={current === href ? "page" : undefined}
    >
      {label}
    </a>
  ));
}

function Actions({ className }: { className: string }) {
  return (
    <div className={className}>
      <ButtonLink size="sm" href={create}>
        Create an organization
      </ButtonLink>
      <ButtonLink size="sm" variant="secondary" href="/auth/start">
        Log in
      </ButtonLink>
    </div>
  );
}

/** The bar of every public page. It needs no script: the phone menu is a native popover. */
export function SiteNav({ current }: { current?: "/" | "/docs" }) {
  return (
    <header className={styles.header}>
      <nav className={styles.bar} aria-label="Silicon Organizations">
        <div className={styles.title}>
          <a
            className={styles.wordmark}
            href={homeHref}
            aria-label="Silicon Organizations"
          >
            <Mark className={styles.mark} />
            <span className={styles.name}>Silicon Organizations</span>
          </a>
        </div>
        <div className={styles.center}>
          <div className={styles.group} data-sq="surface">
            <Links current={current} />
          </div>
        </div>
        <Actions className={styles.actions!} />
        <button
          type="button"
          className={styles.toggle}
          data-sq="surface"
          aria-label="Menu"
          popoverTarget="site-menu"
        >
          <Menu aria-hidden size={20} />
        </button>
        <div id="site-menu" popover="auto" className={styles.menu}>
          <Actions className={styles.menuActions!} />
          <div className={styles.links}>
            <Links current={current} />
          </div>
        </div>
      </nav>
    </header>
  );
}
