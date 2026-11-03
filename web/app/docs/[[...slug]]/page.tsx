import Link from "next/link";
import { notFound } from "next/navigation";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import docs from "@/lib/generated/docs.json";
export const metadata = { title: "Documentation" };
export default async function Page({
  params,
}: {
  params: Promise<{ slug?: string[] }>;
}) {
  const { slug } = await params;
  const id = slug?.[0] ?? "index";
  if (
    (slug?.length ?? 0) > 1 ||
    !Object.prototype.hasOwnProperty.call(docs, id)
  )
    notFound();
  const source = (docs as Record<string, string>)[id]!;
  return (
    <div className="org-landing">
      <header>
        <Link className="org-brand" href="/">
          Silicon Organizations
        </Link>
        <a href="/auth/start">Open your orgs →</a>
      </header>
      <nav className="org-docs-nav" aria-label="Documentation">
        {Object.keys(docs).map((key) => (
          <a
            key={key}
            href={key === "index" ? "/docs" : `/docs/${key}`}
            aria-current={id === key ? "page" : undefined}
          >
            {key === "index" ? "Overview" : key.replaceAll("-", " ")}
          </a>
        ))}
      </nav>
      <article className="org-docs">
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
          }}
        >
          {source}
        </ReactMarkdown>
      </article>
    </div>
  );
}
