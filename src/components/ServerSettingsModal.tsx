import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { FolderOpen, Trash2, X } from "lucide-react";
import { formatGitHubRepoUrl, parseGitHubRepoInput } from "../utils/githubUrl";
import type { ServerProfile } from "../types";

export type SettingsTab = "general" | "github" | "discord";

interface ServerSettingsModalProps {
  profile: ServerProfile;
  discordWebhookUrl: string;
  initialTab: SettingsTab;
  isBusy: boolean;
  onClose: () => void;
  onSave: (
    updated: ServerProfile,
    discordWebhookUrl: string,
    discordChanged: boolean
  ) => Promise<void>;
  onDelete: () => Promise<void>;
}

export function ServerSettingsModal({
  profile,
  discordWebhookUrl,
  initialTab,
  isBusy,
  onClose,
  onSave,
  onDelete,
}: ServerSettingsModalProps) {
  const [tab, setTab] = useState<SettingsTab>(initialTab);
  const [draft, setDraft] = useState<ServerProfile>({ ...profile });
  const [repoUrl, setRepoUrl] = useState(() =>
    formatGitHubRepoUrl(profile.githubOwner, profile.githubRepo)
  );
  const [webhookUrl, setWebhookUrl] = useState(discordWebhookUrl);
  const [testing, setTesting] = useState(false);
  const [testingWebhook, setTestingWebhook] = useState(false);
  const [saving, setSaving] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [feedback, setFeedback] = useState<{ type: "ok" | "error"; text: string } | null>(
    null
  );

  function patch(p: Partial<ServerProfile>) {
    setDraft((prev) => ({ ...prev, ...p }));
  }

  const parsedRepo = parseGitHubRepoInput(repoUrl);

  async function handleOpenFolder() {
    setFeedback(null);
    try {
      await invoke("open_server_folder");
    } catch (e) {
      setFeedback({ type: "error", text: String(e) });
    }
  }

  async function handleTestConnection() {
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
        token: draft.githubToken,
      });
      setFeedback({ type: "ok", text: msg });
    } catch (e) {
      setFeedback({ type: "error", text: String(e) });
    } finally {
      setTesting(false);
    }
  }

  async function handleTestWebhook() {
    setTestingWebhook(true);
    setFeedback(null);
    try {
      const msg = await invoke<string>("test_discord_webhook", {
        webhookUrl: webhookUrl.trim(),
        serverName: draft.name || draft.githubRepo,
      });
      setFeedback({ type: "ok", text: msg });
    } catch (e) {
      setFeedback({ type: "error", text: String(e) });
    } finally {
      setTestingWebhook(false);
    }
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setFeedback(null);
    if (!parsedRepo) {
      setTab("github");
      setFeedback({ type: "error", text: "有効な GitHub リポジトリ URL を入力してください" });
      return;
    }
    setSaving(true);
    try {
      const trimmedWebhook = webhookUrl.trim();
      const discordChanged = trimmedWebhook !== discordWebhookUrl.trim();
      await onSave(
        {
          ...draft,
          githubOwner: parsedRepo.owner,
          githubRepo: parsedRepo.repo,
        },
        trimmedWebhook,
        discordChanged
      );
      onClose();
    } catch (err) {
      setFeedback({ type: "error", text: String(err) });
    } finally {
      setSaving(false);
    }
  }

  async function handleDeleteClick() {
    await onDelete();
    onClose();
  }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal modal-lg modal-fixed" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <span className="modal-title">サーバー設定</span>
          <button type="button" className="icon-btn" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <div className="modal-tabs">
          <button
            type="button"
            className={`modal-tab ${tab === "general" ? "active" : ""}`}
            onClick={() => {
              setTab("general");
              setFeedback(null);
            }}
          >
            基本
          </button>
          <button
            type="button"
            className={`modal-tab ${tab === "github" ? "active" : ""}`}
            onClick={() => {
              setTab("github");
              setFeedback(null);
            }}
          >
            GitHub
          </button>
          <button
            type="button"
            className={`modal-tab ${tab === "discord" ? "active" : ""}`}
            onClick={() => {
              setTab("discord");
              setFeedback(null);
            }}
          >
            通知
          </button>
        </div>

        <form className="modal-form" onSubmit={handleSubmit}>
          <div className="modal-tab-body">
            {feedback && (
              <div className={`notice ${feedback.type}`}>{feedback.text}</div>
            )}

            {tab === "general" && (
              <div className="form-grid">
                <div className="field">
                  <label>サーバー名</label>
                  <input
                    className="input"
                    value={draft.name}
                    onChange={(e) => patch({ name: e.target.value })}
                    placeholder="My Server"
                    required
                  />
                </div>

                <div className="field">
                  <label>サーバーフォルダ</label>
                  <div className="input-row">
                    <div className="readonly-path" title={draft.serverDir}>
                      {draft.serverDir}
                    </div>
                    <button
                      type="button"
                      className="btn"
                      onClick={handleOpenFolder}
                      disabled={isBusy}
                    >
                      <FolderOpen size={14} />
                      <span>開く</span>
                    </button>
                  </div>
                </div>

                <div className="divider" />
                <div className="danger-row">
                  <span className="danger-label">
                    {confirmDelete
                      ? "本当にこのサーバー設定を削除しますか？"
                      : "このサーバー設定を削除"}
                  </span>
                  {confirmDelete ? (
                    <div className="danger-confirm-actions">
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => setConfirmDelete(false)}
                        disabled={isBusy}
                      >
                        キャンセル
                      </button>
                      <button
                        type="button"
                        className="btn btn-danger-sm"
                        onClick={handleDeleteClick}
                        disabled={isBusy}
                      >
                        <Trash2 size={13} />
                        <span>削除する</span>
                      </button>
                    </div>
                  ) : (
                    <button
                      type="button"
                      className="btn btn-danger-sm"
                      onClick={() => setConfirmDelete(true)}
                      disabled={isBusy}
                    >
                      <Trash2 size={13} />
                      <span>削除</span>
                    </button>
                  )}
                </div>
              </div>
            )}

            {tab === "github" && (
              <div className="form-grid">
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
                    value={draft.githubToken}
                    onChange={(e) => patch({ githubToken: e.target.value })}
                    placeholder="github_pat_..."
                    required
                  />
                </div>

                <div>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={handleTestConnection}
                    disabled={testing || !parsedRepo || !draft.githubToken.trim()}
                  >
                    {testing ? "確認中..." : "接続テスト"}
                  </button>
                </div>
              </div>
            )}

            {tab === "discord" && (
              <div className="form-grid">
                <div className="field">
                  <label>Discord Webhook URL</label>
                  <input
                    className="input input-mono"
                    type="password"
                    value={webhookUrl}
                    onChange={(e) => setWebhookUrl(e.target.value)}
                    placeholder="https://discord.com/api/webhooks/..."
                  />
                </div>

                <div>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={handleTestWebhook}
                    disabled={testingWebhook || !webhookUrl.trim()}
                  >
                    {testingWebhook ? "送信中..." : "テスト送信"}
                  </button>
                </div>
              </div>
            )}
          </div>

          <div className="modal-actions">
            <button type="button" className="btn" onClick={onClose}>
              キャンセル
            </button>
            <button
              type="submit"
              className="btn btn-primary btn-modal-save"
              disabled={isBusy || saving}
            >
              {saving ? "保存中..." : "保存"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
