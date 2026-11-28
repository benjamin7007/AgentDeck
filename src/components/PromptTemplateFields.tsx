import ReactMarkdown from "react-markdown";
import { templateFields } from "../lib/prompts";
import { cn } from "../utils";

export const promptInputClass = "w-full rounded-lg border border-border bg-background px-3 py-2 text-[13px] text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
export const promptButtonClass = "inline-flex items-center justify-center gap-1.5 rounded-lg border border-border px-3 py-2 text-[13px] font-medium hover:bg-surface-hover disabled:opacity-50";
export const promptPrimaryClass = "inline-flex items-center justify-center gap-1.5 rounded-lg bg-accent-dark px-3 py-2 text-[13px] font-medium text-white hover:bg-accent disabled:opacity-50";

export function PromptTemplateFields({ body, values, onChange, label }: {
  body: string;
  values: Record<string, string>;
  onChange: (name: string, value: string) => void;
  label: string;
}) {
  const fields = templateFields(body);
  if (!fields.length) return null;

  return (
    <fieldset className="grid min-w-0 gap-2">
      <legend className="mb-2 text-[13px] font-medium">{label}</legend>
      {fields.map(({ name, defaultValue, choices }) => {
        const value = Object.prototype.hasOwnProperty.call(values, name) ? values[name] : defaultValue;
        return (
          <label key={name} className="flex min-w-0 flex-col gap-1 break-words text-[12px] text-secondary">
            {name}
            {choices.length ? (
              <select aria-label={name} className={promptInputClass} value={choices.includes(value) ? value : defaultValue}
                onChange={(event) => onChange(name, event.target.value)}>
                {choices.map((choice) => <option key={choice}>{choice}</option>)}
              </select>
            ) : (
              <input className={promptInputClass} value={value}
                placeholder={defaultValue || undefined} onChange={(event) => onChange(name, event.target.value)} />
            )}
          </label>
        );
      })}
    </fieldset>
  );
}

export function PromptMarkdown({ body, className }: { body: string; className?: string }) {
  return (
    <div className={cn("min-w-0 break-words rounded-lg border border-border bg-background p-3 text-[13px] text-primary [&_h1]:mb-2 [&_h1]:font-semibold [&_h2]:mb-2 [&_h2]:font-semibold [&_li]:ml-5 [&_ol]:list-decimal [&_p]:mb-2 [&_pre]:overflow-x-auto [&_pre]:whitespace-pre-wrap [&_ul]:list-disc", className)}>
      <ReactMarkdown skipHtml components={{
        a: ({ children }) => <span className="underline">{children}</span>,
        img: ({ alt }) => alt ? <span>{alt}</span> : null,
      }}>{body}</ReactMarkdown>
    </div>
  );
}
