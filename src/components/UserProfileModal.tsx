import { useState } from "react";
import { Minus, Plus, X } from "lucide-react";

interface UserProfileModalProps {
  playerName: string;
  javaRamGb: number;
  onClose: () => void;
  onSave: (playerName: string, javaRamGb: number) => Promise<void>;
}

const MIN_RAM = 2;
const MAX_RAM = 32;

export function UserProfileModal({
  playerName,
  javaRamGb,
  onClose,
  onSave,
}: UserProfileModalProps) {
  const [draftName, setDraftName] = useState(playerName);
  const [draftRam, setDraftRam] = useState(String(javaRamGb || 4));
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");

  function stepRam(delta: number) {
    const current = parseInt(draftRam, 10);
    const base = Number.isNaN(current) ? 4 : current;
    const next = Math.min(MAX_RAM, Math.max(MIN_RAM, base + delta));
    setDraftRam(String(next));
  }

  function handleRamChange(val: string) {
    if (/^\d*$/.test(val)) {
      setDraftRam(val);
    }
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    const trimmed = draftName.trim();
    if (!trimmed) {
      setError("表示名を入力してください");
      return;
    }
    const parsedRam = parseInt(draftRam, 10);
    if (Number.isNaN(parsedRam) || parsedRam < MIN_RAM || parsedRam > MAX_RAM) {
      setError(`割当メモリは ${MIN_RAM}〜${MAX_RAM} GB の間で入力してください`);
      return;
    }

    setSaving(true);
    setError("");
    try {
      await onSave(trimmed, parsedRam);
      onClose();
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  }

  const parsedNum = parseInt(draftRam, 10);

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal modal-md" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <span className="modal-title">プロフィール設定</span>
          <button type="button" className="icon-btn" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <form className="modal-form" onSubmit={handleSubmit}>
          {error && <div className="notice error">{error}</div>}

          <div className="form-grid">
            <div className="field">
              <label>表示名</label>
              <input
                className="input"
                value={draftName}
                onChange={(e) => setDraftName(e.target.value)}
                placeholder="Player"
                required
              />
            </div>

            <div className="field">
              <label>割当メモリ (GB)</label>
              <div className="stepper">
                <input
                  className="stepper-input"
                  type="text"
                  inputMode="numeric"
                  value={draftRam}
                  onChange={(e) => handleRamChange(e.target.value)}
                />
                <button
                  type="button"
                  className="stepper-btn"
                  onClick={() => stepRam(-1)}
                  disabled={!Number.isNaN(parsedNum) && parsedNum <= MIN_RAM}
                  title="減らす"
                >
                  <Minus size={14} />
                </button>
                <button
                  type="button"
                  className="stepper-btn"
                  onClick={() => stepRam(1)}
                  disabled={!Number.isNaN(parsedNum) && parsedNum >= MAX_RAM}
                  title="増やす"
                >
                  <Plus size={14} />
                </button>
              </div>
            </div>
          </div>

          <div className="modal-actions">
            <button type="button" className="btn" onClick={onClose}>
              キャンセル
            </button>
            <button
              type="submit"
              className="btn btn-primary btn-modal-save"
              disabled={saving}
            >
              保存
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
