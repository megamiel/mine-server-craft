import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  Check,
  Copy,
  Play,
  RefreshCw,
  Settings,
  Share2,
  Square,
  Terminal,
  Upload,
} from "lucide-react";
import type { ProgressEvent, RemoteStatusSnapshot, ServerProfile } from "../types";
import type { SettingsTab } from "./ServerSettingsModal";

interface ServerMainProps {
  profile: ServerProfile;
  playerName: string;
  remote: RemoteStatusSnapshot | null;
  phase: string;
  activeAddress: string;
  hamachiIp: string | null;
  progress: ProgressEvent | null;
  logs: string[];
  logSeq: number;
  error: string;
  notice: string;
  refreshing: boolean;
  isConfigured: boolean;
  onRefresh: () => void;
  onStart: () => void;
  onStopAndSave: () => void;
  onForceUnlock: () => void;
  onSendCommand: (cmd: string) => Promise<void>;
  onOpenInvite: () => void;
  onOpenSettings: (initialTab?: SettingsTab) => void;
  onDirectInitialUpload: (sourceDir: string) => Promise<void>;
}

function formatLocalTime(iso: string): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  const h = String(d.getHours()).padStart(2, "0");
  const min = String(d.getMinutes()).padStart(2, "0");
  return `${m}/${day} ${h}:${min}`;
}

export function ServerMain({
  profile,
  playerName,
  remote,
  phase,
  activeAddress,
  hamachiIp,
  progress,
  logs,
  logSeq,
  error,
  notice,
  refreshing,
  isConfigured,
  onRefresh,
  onStart,
  onStopAndSave,
  onForceUnlock,
  onSendCommand,
  onOpenInvite,
  onOpenSettings,
  onDirectInitialUpload,
}: ServerMainProps) {
  const [tab, setTab] = useState<"status" | "console">("status");
  const [seenLogSeq, setSeenLogSeq] = useState<number>(logSeq);
  const [copiedAddr, setCopiedAddr] = useState(false);
  const [cmdInput, setCmdInput] = useState("");
  const logEndRef = useRef<HTMLDivElement>(null);

  const isBusy = phase === "starting" || phase === "stopping" || phase === "uploading";
  const isSelfHosting = phase === "running";
  const remoteOnline = remote?.status.status === "online";

  useEffect(() => {
    if (tab === "console" || logSeq < seenLogSeq) {
      setSeenLogSeq(logSeq);
    }
  }, [tab, logSeq, seenLogSeq]);

  const unreadLogs = tab === "console" ? 0 : Math.max(0, logSeq - seenLogSeq);

  useEffect(() => {
    if (tab === "console") {
      logEndRef.current?.scrollIntoView({ behavior: "auto" });
    }
  }, [logs, tab]);

  async function handleCopyAddress(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedAddr(true);
      setTimeout(() => setCopiedAddr(false), 1600);
    } catch {
      // handled silently
    }
  }

  async function handlePickInitialUpload() {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "アップロードするサーバーフォルダを選択",
    });
    if (typeof selected === "string") {
      await onDirectInitialUpload(selected);
    }
  }

  async function handleSubmitCmd(e: React.FormEvent) {
    e.preventDefault();
    const cmd = cmdInput.trim();
    if (!cmd) return;
    setCmdInput("");
    await onSendCommand(cmd);
  }

  const canInvite =
    profile.githubOwner.trim() !== "" &&
    profile.githubRepo.trim() !== "" &&
    profile.githubToken.trim() !== "";

  return (
    <section className="workspace">
      <header className="workspace-header">
        <div className="workspace-title-group">
          <h2 className="workspace-title">
            {profile.name || profile.githubRepo || "未設定のサーバー"}
          </h2>
          {profile.githubRepo && (
            <span className="workspace-repo">
              {profile.githubOwner}/{profile.githubRepo}
            </span>
          )}
        </div>
        <div className="workspace-actions">
          <button
            type="button"
            className="btn btn-sm"
            onClick={onOpenInvite}
            disabled={isBusy || !canInvite}
            title="招待コードを表示"
          >
            <Share2 size={13} />
            <span>招待</span>
          </button>
          <button
            type="button"
            className="icon-btn"
            onClick={onRefresh}
            disabled={refreshing || isBusy || !isConfigured}
            title="状態を更新"
          >
            <RefreshCw size={15} className={refreshing ? "spin" : ""} />
          </button>
          <button
            type="button"
            className="icon-btn"
            onClick={() => onOpenSettings("general")}
            disabled={isBusy || isSelfHosting}
            title="サーバー設定"
          >
            <Settings size={15} />
          </button>
        </div>
      </header>

      <div className="tab-bar">
        <button
          type="button"
          className={`tab-btn ${tab === "status" ? "active" : ""}`}
          onClick={() => setTab("status")}
        >
          ステータス
        </button>
        <button
          type="button"
          className={`tab-btn ${tab === "console" ? "active" : ""}`}
          onClick={() => setTab("console")}
        >
          <Terminal size={13} />
          <span>コンソール</span>
          {unreadLogs > 0 && (
            <span className="tab-badge">
              {unreadLogs > 999 ? "999+" : unreadLogs}
            </span>
          )}
        </button>
      </div>

      {tab === "status" && (
        <div className="workspace-body">
          <div className="center-stage">
            <div className="status-row">
              <span
                className={`dot ${
                  isBusy ? "busy" : isSelfHosting || remoteOnline ? "online" : ""
                }`}
              />
              <h1 className="status-title">
                {isBusy
                  ? phase === "starting"
                    ? "起動準備中"
                    : phase === "stopping"
                      ? "停止中"
                      : "ワールドを保存中"
                  : isSelfHosting
                    ? "ホスト中"
                    : remoteOnline
                      ? `${remote?.status.host} が稼働中`
                      : "オフライン"}
              </h1>
            </div>

            {!isBusy && !isSelfHosting && !remoteOnline && remote?.status.lastSavedBy && (
              <p className="status-sub">
                最終保存: {remote.status.lastSavedBy} ·{" "}
                {formatLocalTime(remote.status.lastSavedAt)}
              </p>
            )}

            {!isBusy && (isSelfHosting || remoteOnline) && (
              <div className="address-box">
                <span className="address-value">
                  {isSelfHosting ? activeAddress : remote?.status.address}
                </span>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() =>
                    handleCopyAddress(
                      isSelfHosting ? activeAddress : remote?.status.address || ""
                    )
                  }
                >
                  {copiedAddr ? <Check size={13} /> : <Copy size={13} />}
                  <span>{copiedAddr ? "コピー済" : "コピー"}</span>
                </button>
              </div>
            )}

            {isBusy && progress && (
              <div className="progress-wrap">
                <div className="progress-track">
                  <div
                    className="progress-fill"
                    style={{ width: `${Math.round(progress.percent)}%` }}
                  />
                </div>
                <div className="progress-label">
                  <span>{progress.message}</span>
                  <span>{Math.round(progress.percent)}%</span>
                </div>
              </div>
            )}

            {!isBusy && !isSelfHosting && !remoteOnline && (
              <div className="primary-action-group">
                {!isConfigured ? (
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={() => onOpenSettings("github")}
                  >
                    <Settings size={15} />
                    <span>設定を完了する</span>
                  </button>
                ) : remote && !remote.hasWorldRelease ? (
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={handlePickInitialUpload}
                  >
                    <Upload size={15} />
                    <span>初回アップロード</span>
                  </button>
                ) : (
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={onStart}
                    disabled={!hamachiIp}
                  >
                    <Play size={15} />
                    <span>サーバーを起動</span>
                  </button>
                )}

                {isConfigured && !hamachiIp && (
                  <p className="status-hint">Hamachi を起動してください</p>
                )}
              </div>
            )}

            {!isBusy && isSelfHosting && (
              <button
                type="button"
                className="btn btn-danger"
                onClick={onStopAndSave}
              >
                <Square size={14} />
                <span>停止して保存</span>
              </button>
            )}

            {!isBusy &&
              !isSelfHosting &&
              remoteOnline &&
              (remote?.isStale || remote?.status.host === playerName) && (
                <button
                  type="button"
                  className="btn-ghost-link"
                  onClick={onForceUnlock}
                >
                  {remote?.status.host === playerName
                    ? "前回のロックを解除"
                    : `${remote?.minutesSinceUpdate} 分以上応答なし · ロックを強制解除`}
                </button>
              )}

            {error && <div className="notice error">{error}</div>}
            {notice && <div className="notice ok">{notice}</div>}
          </div>
        </div>
      )}

      {tab === "console" && (
        <div className="console-panel">
          <div className="console-logs-full">
            {logs.length > 0 ? (
              <>
                {logs.join("\n")}
                <div ref={logEndRef} />
              </>
            ) : (
              <div className="console-empty">ログはまだありません</div>
            )}
          </div>
          <form className="console-input-row" onSubmit={handleSubmitCmd}>
            <input
              className="console-input"
              placeholder={isSelfHosting ? "コマンドを入力..." : "サーバー停止中"}
              value={cmdInput}
              onChange={(e) => setCmdInput(e.target.value)}
              disabled={!isSelfHosting}
            />
          </form>
        </div>
      )}
    </section>
  );
}
