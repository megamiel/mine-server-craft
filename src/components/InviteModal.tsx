import { useState } from "react";
import { Check, Copy, X } from "lucide-react";

interface InviteModalProps {
  serverName: string;
  code: string;
  onClose: () => void;
}

export function InviteModal({ serverName, code, onClose }: InviteModalProps) {
  const [copied, setCopied] = useState(false);

  async function handleCopy() {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // ignore
    }
  }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal modal-md" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <span className="modal-title">{serverName} の招待コード</span>
          <button type="button" className="icon-btn" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <div className="input-row">
          <input
            className="input input-mono"
            value={code}
            readOnly
            onFocus={(e) => e.currentTarget.select()}
          />
          <button type="button" className="btn" onClick={handleCopy}>
            {copied ? <Check size={14} /> : <Copy size={14} />}
            <span>{copied ? "コピー済" : "コピー"}</span>
          </button>
        </div>

        <div className="modal-actions">
          <button type="button" className="btn" onClick={onClose}>
            閉じる
          </button>
        </div>
      </div>
    </div>
  );
}
