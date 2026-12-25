import { notFound } from "next/navigation";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { SiteNav } from "@/components/landing/site-nav";
import docs from "@/lib/generated/docs.json";
import styles from "./docs.module.css";

const pages: Record<string, string> = docs;
const ids = ["index", ...Object.keys(pages).filter((id) => id !== "index")];
const label = (id: string) =>
  id === "index" ? "Overview" : id === "api" ? "API" : id.replaceAll("-", " ");

export const metadata = { title: "Documentation" };
export const generateStaticParams = () =>
  ids.map((id) => ({ slug: id === "index" ? [] : [id] }));

export default async function Page({
  params,
}: {
  params: Promise<{ slug?: string[] }>;
}) {
  const { slug } = await params;
  const id = slug?.[0] ?? "index";
  if ((slug?.length ?? 0) > 1 || !Object.hasOwn(pages, id)) notFound();
  return (
    <div className={styles.page}>
      <a className="skip-link" href="#main">
        Skip to content
      </a>
      <SiteNav current="/docs" />
      <div className={styles.body}>
        <nav className={styles.nav} aria-label="Documentation">
          {ids.map((key) => (
            <a
              key={key}
              data-sq="surface"
              href={key === "index" ? "/docs" : `/docs/${key}`}
              aria-current={id === key ? "page" : undefined}
            >
              {label(key)}
            </a>
          ))}
        </nav>
        <main id="main" className={styles.prose}>
          <ReactMarkdown
            remarkPlugins={[remarkGfm]}
            components={{
              a: ({ href, children }) => {
                const local = href?.match(/^([a-z0-9-]+)\.md(#.*)?$/);
                return (
                  <a
                    href={
                      local
                        ? `/docs/${local[1] === "index" ? "" : local[1]}${local[2] ?? ""}`
                        : href
                    }
                  >
                    {children}
                  </a>
                );
              },
              table: ({ children }) => (
                <div
                  className={styles.table}
                  tabIndex={0}
                  role="region"
                  aria-label="Table"
                >
                  <table>{children}</table>
                </div>
              ),
            }}
          >
            {pages[id]!}
          </ReactMarkdown>
        </main>
      </div>
    </div>
  );
}
