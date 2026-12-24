import { useState } from "react";
import { useStore, useT } from "@/store";
import type { QuestionRequest } from "@/types";
import { Icon } from "./Icon";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";

/** The agent paused mid-run to ask the human a question (ask_user tool). */
export function QuestionModal() {
  const t = useT();
  const req: QuestionRequest | null = useStore((s) => s.questionReq);
  const respondQuestion = useStore((s) => s.respondQuestion);
  const [draft, setDraft] = useState("");
  if (!req) return null;

  const answer = (text: string) => {
    const v = text.trim();
    if (!v) return;
    respondQuestion(v);
    setDraft("");
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4">
      <div className="w-[480px] max-w-[95vw] rounded-xl border border-border bg-card p-4 shadow-2xl">
        <div className="flex items-center gap-2">
          <Icon name="users" size={16} className="text-foreground" />
          <span className="text-sm font-semibold text-foreground">{t.questionTitle}</span>
        </div>
        <p className="mt-2 text-[13.5px] leading-relaxed text-foreground">{req.question}</p>
        {req.choices.length > 0 && (
          <div className="mt-3 flex flex-wrap gap-2">
            {req.choices.map((c) => (
              <Button key={c} variant="outline" size="sm" onClick={() => answer(c)}>
                {c}
              </Button>
            ))}
          </div>
        )}
        <div className="mt-3 flex gap-2">
          <Input
            autoFocus
            placeholder={t.questionPlaceholder}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") answer(draft);
            }}
          />
          <Button onClick={() => answer(draft)} disabled={!draft.trim()}>
            {t.send}
          </Button>
        </div>
      </div>
    </div>
  );
}
