import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Plus, X } from "lucide-react";
import { parseGitHubRepoInput } from "../utils/githubUrl";
import { FolderPicker } from "./FolderPicker";

interface AddServerModalProps {
  currentPlayerName: string;
  isOnboarding?: boolean;
  onClose?: () => void;
  onImportInvite: (code: string, playerName: string) => Promise<void>;
  onCreateManual: (data: {
    playerName: string;
    name: string;
    githubOwner: string;
    githubRepo: string;
    githubToken: string;
    initialUploadDir: string;
  }) => Promise<void>;
}

export function AddServerModal({
  currentPlayerName,
  isOnboarding = false,
  onClose,
  onImportInvite,
  onCreateManual,
}: AddServerModalProps) {
  const [mode, setMode] = useState<"invite" | "manual">("invite");
  const [playerName, setPlayerName] = useState(currentPlayerName);
  const [inviteCode, setInviteCode] = useState("");
  const [name, setName] = useState("");
  const [repoUrl, setRepoUrl] = useState("");
  const [token, setToken] = useState("");
  const [initialUploadDir, setInitialUploadDir] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [testing, setTesting] = useState(false);
  const [feedback, setFeedback] = useState<{ type: "ok" | "error"; text: string } | null>(
    null
  );

  const needsPlayerName = currentPlayerName.trim() === "";

  const parsedRepo = parseGitHubRepoInput(repoUrl);

  async function handleTest() {
    if (!parsedRepo) {
      setFeedback({ type: "error", text: "有効な GitHub リポジトリ URL を入力してください" });
      return;
    }
    setTesting(true);
    setFeedback(null);
    try {
      const msg = await invoke<string>("test_github_connection", {
        owner: parsedRepo.owner,
        repo: parsedRepo.repo,
        token,
      });
      setFeedback({ type: "ok", text: msg });
    } catch (e) {
      setFeedback({ type: "error", text: String(e) });
    } finally {
      setTesting(false);
    }
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setFeedback(null);
    const resolvedPlayer = (needsPlayerName ? playerName : currentPlayerName).trim();
    if (!resolvedPlayer) {
      setFeedback({ type: "error", text: "表示名を入力してください" });
      return;
    }

    setSubmitting(true);
    try {
      if (mode === "invite") {
        await onImportInvite(inviteCode.trim(), resolvedPlayer);
      } else {
        if (!parsedRepo) {
          setFeedback({ type: "error", text: "有効な GitHub リポジトリ URL を入力してください" });
          setSubmitting(false);
          return;
        }
        await onCreateManual({
          playerName: resolvedPlayer,
          name: name.trim() || parsedRepo.repo,
          githubOwner: parsedRepo.owner,
          githubRepo: parsedRepo.repo,
          githubToken: token.trim(),
          initialUploadDir,
        });
      }
      onClose?.();
    } catch (err) {
      setFeedback({ type: "error", text: String(err) });
    } finally {
      setSubmitting(false);
    }
  }

  const content = (
    <div
      className={
        isOnboarding ? "onboarding-card modal-fixed" : "modal modal-md modal-fixed"
      }
      onClick={(e) => e.stopPropagation()}
    >
      <div className="modal-header">
        <span className="modal-title">
          {isOnboarding ? "MineServerCraft" : "サーバーを追加"}
        </span>
        {!isOnboarding && onClose && (
          <button type="button" className="icon-btn" onClick={onClose}>
            <X size={15} />
          </button>
        )}
      </div>

      <div className="modal-tabs">
        <button
          type="button"
          className={`modal-tab ${mode === "invite" ? "active" : ""}`}
          onClick={() => {
            setMode("invite");
            setFeedback(null);
          }}
        >
          招待コードで参加
        </button>
        <button
          type="button"
          className={`modal-tab ${mode === "manual" ? "active" : ""}`}
          onClick={() => {
            setMode("manual");
            setFeedback(null);
          }}
        >
          新規作成
        </button>
      </div>

      <form className="modal-form" onSubmit={handleSubmit}>
        <div className="modal-tab-body">
          {feedback && <div className={`notice ${feedback.type}`}>{feedback.text}</div>}

          {needsPlayerName && (
          <div className="field">
            <label>表示名</label>
            <input
              className="input"
              value={playerName}
              onChange={(e) => setPlayerName(e.target.value)}
              placeholder="Player"
              required
            />
          </div>
        )}

        {mode === "invite" ? (
          <div className="field">
            <label>招待コード</label>
            <input
              className="input input-mono"
              value={inviteCode}
              onChange={(e) => setInviteCode(e.target.value)}
              placeholder="MSC1:..."
              required
            />
          </div>
        ) : (
          <>
            <div className="field">
              <label>サーバー名</label>
              <input
                className="input"
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="My Server"
                required
              />
            </div>
            <div className="field">
              <label>リポジトリ URL</label>
              <input
                className="input input-mono"
                value={repoUrl}
                onChange={(e) => setRepoUrl(e.target.value)}
                placeholder="https://github.com/owner/repo"
                required
              />
            </div>
            <div className="field">
              <label>GitHub PAT</label>
              <input
                className="input input-mono"
                type="password"
                value={token}
                onChange={(e) => setToken(e.target.value)}
                placeholder="github_pat_..."
                required
              />
            </div>
            <div className="field">
              <label>初回アップロード元フォルダ</label>
              <FolderPicker
                value={initialUploadDir}
                onChange={setInitialUploadDir}
                clearable
                disabled={submitting}
              />
            </div>
            <div>
              <button
                type="button"
                className="btn btn-sm"
                onClick={handleTest}
                disabled={testing || !parsedRepo || !token.trim()}
              >
                {testing ? "確認中..." : "接続テスト"}
              </button>
            </div>
          </>
        )}
        </div>

        <div className="modal-actions">
          {!isOnboarding && onClose && (
            <button type="button" className="btn" onClick={onClose}>
              キャンセル
            </button>
          )}
          <button
            type="submit"
            className="btn btn-primary btn-modal-save"
            disabled={submitting}
          >
            <Plus size={14} />
            <span>{mode === "invite" ? "参加" : "作成"}</span>
          </button>
        </div>
      </form>
    </div>
  );

  if (isOnboarding) {
    return <div className="onboarding-shell">{content}</div>;
  }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      {content}
    </div>
  );
}
