import { useState } from "react";
import { useStore, useT } from "../store";
import type { QuestionRequest } from "../types";
import { Icon } from "./Icon";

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
    <div className="overlay">
      <div className="modal perm-modal">
        <div className="modal-title">
          <Icon name="users" size={16} /> {t.questionTitle}
        </div>
        <p className="perm-summary">{req.question}</p>
        {req.choices.length > 0 && (
          <div className="question-choices">
            {req.choices.map((c) => (
              <button key={c} type="button" className="secondary" onClick={() => answer(c)}>
                {c}
              </button>
            ))}
          </div>
        )}
        <div className="composer-mini">
          <input
            autoFocus
            placeholder={t.questionPlaceholder}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                answer(draft);
              }
            }}
          />
          <button className="primary" disabled={!draft.trim()} onClick={() => answer(draft)}>
            {t.send}
          </button>
        </div>
      </div>
    </div>
  );
}
