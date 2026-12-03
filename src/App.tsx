import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import {
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  FolderOpen,
  Play,
  Plus,
  RefreshCw,
  Settings,
  Square,
  Trash2,
  Upload,
} from "lucide-react";
import type {
  AppConfig,
  ProgressEvent,
  RemoteStatusSnapshot,
  RuntimeSnapshot,
  ServerProfile,
} from "./types";
import "./App.css";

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

function getActiveProfile(cfg: AppConfig | null): ServerProfile | null {
  if (!cfg || cfg.profiles.length === 0) return null;
  return cfg.profiles.find((p) => p.id === cfg.activeProfileId) ?? cfg.profiles[0];
}

function isProfileConfigured(cfg: AppConfig | null, p: ServerProfile | null): boolean {
  if (!cfg || !p) return false;
  return (
    cfg.playerName.trim() !== "" &&
    p.githubOwner.trim() !== "" &&
    p.githubRepo.trim() !== "" &&
    p.githubToken.trim() !== "" &&
    p.serverDir.trim() !== ""
  );
}

export default function App() {
  const [view, setView] = useState<"main" | "settings">("main");
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [remote, setRemote] = useState<RemoteStatusSnapshot | null>(null);
  const [phase, setPhase] = useState<string>("idle");
  const [activeAddress, setActiveAddress] = useState<string>("");
  const [progress, setProgress] = useState<ProgressEvent | null>(null);
  const [error, setError] = useState<string>("");
  const [notice, setNotice] = useState<string>("");
  const [refreshing, setRefreshing] = useState(false);
  const [copied, setCopied] = useState(false);
  const [hamachiIp, setHamachiIp] = useState<string | null>(null);

  // Console
  const [logs, setLogs] = useState<string[]>([]);
  const [showConsole, setShowConsole] = useState(false);
  const [cmdInput, setCmdInput] = useState("");
  const logEndRef = useRef<HTMLDivElement>(null);

  // Close confirmation modal
  const [closePrompt, setClosePrompt] = useState(false);

  // Initial upload (admin)
  const [initSourceDir, setInitSourceDir] = useState("");
  const [uploadBase, setUploadBase] = useState(true);
  const [uploadWorld, setUploadWorld] = useState(true);

  const activeProfile = getActiveProfile(config);
  const isConfigured = isProfileConfigured(config, activeProfile);
  const isBusy = phase === "starting" || phase === "stopping" || phase === "uploading";
  const isSelfHosting = phase === "running";

  function updateActiveProfile(patch: Partial<ServerProfile>) {
    if (!config || !activeProfile) return;
    setConfig({
      ...config,
      profiles: config.profiles.map((p) =>
        p.id === activeProfile.id ? { ...p, ...patch } : p
      ),
    });
  }

  async function refreshStatus() {
    setRefreshing(true);
    setError("");
    try {
      const [snap, ip] = await Promise.all([
        invoke<RemoteStatusSnapshot>("fetch_remote_status"),
        invoke<string | null>("detect_hamachi"),
      ]);
      setRemote(snap);
      setHamachiIp(ip);
    } catch (e) {
      setRemote(null);
      setError(String(e));
    } finally {
      setRefreshing(false);
    }
  }

  async function handleSwitchProfile(profileId: string) {
    if (!config || isBusy || isSelfHosting) return;
    const nextCfg: AppConfig = { ...config, activeProfileId: profileId };
    setError("");
    setNotice("");
    setRemote(null);
    try {
      const saved = await invoke<AppConfig>("save_config", { cfg: nextCfg });
      setConfig(saved);
      const nextProf = getActiveProfile(saved);
      if (nextProf) setInitSourceDir(nextProf.serverDir);
      if (isProfileConfigured(saved, nextProf)) {
        await refreshStatus();
      } else {
        setView("settings");
      }
    } catch (e) {
      setError(String(e));
    }
  }

  async function handleAddProfile() {
    if (!config || isBusy || isSelfHosting) return;
    setError("");
    setNotice("");
    try {
      const created = await invoke<ServerProfile>("new_profile_template", {
        index: config.profiles.length + 1,
      });
      const nextCfg: AppConfig = {
        ...config,
        activeProfileId: created.id,
        profiles: [...config.profiles, created],
      };
      const saved = await invoke<AppConfig>("save_config", { cfg: nextCfg });
      setConfig(saved);
      setInitSourceDir(created.serverDir);
      setRemote(null);
    } catch (e) {
      setError(String(e));
    }
  }

  async function handleDeleteActiveProfile() {
    if (!config || !activeProfile || config.profiles.length <= 1) return;
    const remaining = config.profiles.filter((p) => p.id !== activeProfile.id);
    const nextCfg: AppConfig = {
      ...config,
      activeProfileId: remaining[0].id,
      profiles: remaining,
    };
    setError("");
    setNotice("");
    try {
      const saved = await invoke<AppConfig>("save_config", { cfg: nextCfg });
      setConfig(saved);
      const nextProf = getActiveProfile(saved);
      if (nextProf) setInitSourceDir(nextProf.serverDir);
      setRemote(null);
    } catch (e) {
      setError(String(e));
    }
  }

  useEffect(() => {
    let unlistenProgress: (() => void) | undefined;
    let unlistenLog: (() => void) | undefined;
    let unlistenClose: (() => void) | undefined;

    (async () => {
      try {
        const cfg = await invoke<AppConfig>("get_config");
        setConfig(cfg);
        const prof = getActiveProfile(cfg);
        if (prof) setInitSourceDir(prof.serverDir);

        const rt = await invoke<RuntimeSnapshot>("get_runtime_snapshot");
        setPhase(rt.phase);
        setActiveAddress(rt.activeAddress);
        setLogs(rt.logs);

        const ip = await invoke<string | null>("detect_hamachi");
        setHamachiIp(ip);

        if (!isProfileConfigured(cfg, prof)) {
          setView("settings");
        } else {
          await refreshStatus();
        }
      } catch (e) {
        setError(String(e));
      }

      unlistenProgress = await listen<ProgressEvent>("sync-progress", (ev) => {
        setProgress(ev.payload);
        setPhase(ev.payload.phase);
      });

      unlistenLog = await listen<string>("server-log", (ev) => {
        setLogs((prev) => {
          const next = [...prev, ev.payload];
          return next.length > 500 ? next.slice(next.length - 500) : next;
        });
      });

      unlistenClose = await listen<string>("close-requested", (ev) => {
        if (ev.payload === "running") {
          setClosePrompt(true);
        } else {
          setNotice("同期処理が完了するまでウィンドウを閉じないでください。");
        }
      });
    })();

    return () => {
      unlistenProgress?.();
      unlistenLog?.();
      unlistenClose?.();
    };
  }, []);

  useEffect(() => {
    if (showConsole) {
      logEndRef.current?.scrollIntoView({ behavior: "auto" });
    }
  }, [logs, showConsole]);

  async function handleStart() {
    setError("");
    setNotice("");
    setLogs([]);
    setPhase("starting");
    setProgress({ phase: "starting", percent: 2, message: "起動準備中..." });
    try {
      const addr = await invoke<string>("start_server");
      setActiveAddress(addr);
      setPhase("running");
      setProgress(null);
      await refreshStatus();
    } catch (e) {
      setError(String(e));
      setPhase("idle");
      setProgress(null);
    }
  }

  async function handleStopAndSave(exitAfter = false) {
    setClosePrompt(false);
    setError("");
    setNotice("");
    setPhase("stopping");
    setProgress({ phase: "stopping", percent: 5, message: "サーバーを停止中..." });
    try {
      await invoke("stop_and_save_server");
      setPhase("idle");
      setActiveAddress("");
      setProgress(null);
      setNotice("ワールドを保存して停止しました。");
      await refreshStatus();
      if (exitAfter) {
        await getCurrentWindow().close();
      }
    } catch (e) {
      setError(String(e));
      setPhase("idle");
      setProgress(null);
    }
  }

  async function handleForceUnlock() {
    setError("");
    setNotice("");
    try {
      await invoke("force_unlock");
      setNotice("ロックを解除しました。");
      await refreshStatus();
    } catch (e) {
      setError(String(e));
    }
  }

  async function handleCopy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      setError("クリップボードへのコピーに失敗しました");
    }
  }

  async function handleSendCommand(e: React.FormEvent) {
    e.preventDefault();
    if (!cmdInput.trim()) return;
    try {
      await invoke("send_server_command", { command: cmdInput.trim() });
      setCmdInput("");
    } catch (err) {
      setError(String(err));
    }
  }

  async function handleSaveConfig(e: React.FormEvent) {
    e.preventDefault();
    if (!config) return;
    setError("");
    setNotice("");
    try {
      const saved = await invoke<AppConfig>("save_config", { cfg: config });
      setConfig(saved);
      setNotice("設定を保存しました。");
      setView("main");
      await refreshStatus();
    } catch (err) {
      setError(String(err));
    }
  }

  async function handleTestConnection() {
    if (!activeProfile) return;
    setError("");
    setNotice("");
    try {
      const msg = await invoke<string>("test_github_connection", {
        owner: activeProfile.githubOwner,
        repo: activeProfile.githubRepo,
        token: activeProfile.githubToken,
      });
      setNotice(msg);
    } catch (err) {
      setError(String(err));
    }
  }

  async function handlePickFolder(target: "serverDir" | "initSource") {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "フォルダを選択",
    });
    if (typeof selected === "string") {
      if (target === "serverDir") {
        updateActiveProfile({ serverDir: selected });
      } else if (target === "initSource") {
        setInitSourceDir(selected);
      }
    }
  }

  async function handleInitialUpload() {
    if (!config || !initSourceDir.trim()) return;
    setError("");
    setNotice("");
    try {
      const saved = await invoke<AppConfig>("save_config", { cfg: config });
      setConfig(saved);
      setPhase("uploading");
      setProgress({ phase: "uploading", percent: 2, message: "アップロード準備中..." });
      const msg = await invoke<string>("upload_initial_server", {
        sourceDir: initSourceDir.trim(),
        uploadBase,
        uploadWorld,
      });
      setPhase("idle");
      setProgress(null);
      setNotice(msg);
      await refreshStatus();
    } catch (err) {
      setError(String(err));
      setPhase("idle");
      setProgress(null);
    }
  }

  const remoteOnline = remote?.status.status === "online";

  return (
    <div className="app-shell">
      <header className="header">
        <div className="header-left">
          <span className="brand">MineServerCraft</span>
          {config && config.profiles.length > 0 && view === "main" && (
            <select
              className="profile-select"
              value={config.activeProfileId}
              onChange={(e) => handleSwitchProfile(e.target.value)}
              disabled={isBusy || isSelfHosting}
              title="サーバーを切り替え"
            >
              {config.profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name || p.githubRepo || "未設定のサーバー"}
                </option>
              ))}
            </select>
          )}
        </div>
        <div className="header-actions">
          {view === "main" && isConfigured && (
            <button
              className="icon-btn"
              onClick={refreshStatus}
              disabled={refreshing || isBusy}
              title="状態を更新"
            >
              <RefreshCw size={15} className={refreshing ? "spin" : ""} />
            </button>
          )}
          <button
            className={`icon-btn ${view === "settings" ? "active" : ""}`}
            onClick={() => {
              setError("");
              setNotice("");
              setView(view === "main" ? "settings" : "main");
            }}
            disabled={isBusy || isSelfHosting}
            title="設定"
          >
            <Settings size={15} />
          </button>
        </div>
      </header>

      <main className="main">
        {view === "main" && (
          <>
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
                      ? "あなたがホスト中"
                      : remoteOnline
                        ? `${remote?.status.host} さんが稼働中`
                        : "オフライン"}
                </h1>
              </div>

              {!isBusy && !isSelfHosting && !remoteOnline && remote?.status.lastSavedBy && (
                <p className="status-sub">
                  最終保存: {remote.status.lastSavedBy} ·{" "}
                  {formatLocalTime(remote.status.lastSavedAt)}
                </p>
              )}

              {!isBusy && !isSelfHosting && !remoteOnline && !hamachiIp && (
                <p className="status-sub">
                  Hamachi が未検出です（起動してからサーバーを立ててください）
                </p>
              )}

              {!isBusy && (isSelfHosting || remoteOnline) && (
                <div className="address-box">
                  <span className="address-value">
                    {isSelfHosting ? activeAddress : remote?.status.address}
                  </span>
                  <button
                    className="btn btn-sm"
                    onClick={() =>
                      handleCopy(isSelfHosting ? activeAddress : remote?.status.address || "")
                    }
                  >
                    {copied ? <Check size={13} /> : <Copy size={13} />}
                    {copied ? "コピー済" : "コピー"}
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
                <>
                  <button
                    className="btn btn-primary"
                    onClick={handleStart}
                    disabled={!isConfigured || !hamachiIp}
                  >
                    <Play size={15} />
                    サーバーを起動
                  </button>
                  {remote && !remote.hasWorldRelease && (
                    <p className="status-sub">
                      まだクラウドにワールドがありません。右上の設定から初回アップロードを行ってください。
                    </p>
                  )}
                </>
              )}

              {!isBusy && isSelfHosting && (
                <button
                  className="btn btn-danger"
                  onClick={() => handleStopAndSave(false)}
                >
                  <Square size={14} />
                  停止して保存
                </button>
              )}

              {!isBusy &&
                !isSelfHosting &&
                remoteOnline &&
                (remote?.isStale || remote?.status.host === config?.playerName) && (
                  <button className="btn-ghost-link" onClick={handleForceUnlock}>
                    {remote?.status.host === config?.playerName
                      ? "前回の起動ロックが残っています（オフラインに戻す）"
                      : `応答が ${remote?.minutesSinceUpdate} 分以上ありません（ロックを強制解除）`}
                  </button>
                )}

              {error && <div className="notice error">{error}</div>}
              {notice && <div className="notice ok">{notice}</div>}
            </div>

            {(isSelfHosting || logs.length > 0) && (
              <div className="console-section">
                <button
                  className="console-toggle"
                  onClick={() => setShowConsole((v) => !v)}
                >
                  {showConsole ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                  コンソールログ ({logs.length})
                </button>
                {showConsole && (
                  <div className="console-box">
                    <div className="console-logs">
                      {logs.join("\n")}
                      <div ref={logEndRef} />
                    </div>
                    {isSelfHosting && (
                      <form className="console-input-row" onSubmit={handleSendCommand}>
                        <input
                          className="console-input"
                          placeholder="コマンドを入力 (例: say hello)"
                          value={cmdInput}
                          onChange={(e) => setCmdInput(e.target.value)}
                        />
                      </form>
                    )}
                  </div>
                )}
              </div>
            )}
          </>
        )}

        {view === "settings" && config && activeProfile && (
          <div className="settings-wrap">
            {error && <div className="notice error">{error}</div>}
            {notice && <div className="notice ok">{notice}</div>}

            {isBusy && progress && (
              <div className="progress-wrap" style={{ maxWidth: "100%" }}>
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

            {/* Common player name */}
            <div className="field">
              <label>あなたの表示名（全サーバー共通・ホスト時に友達へ表示されます）</label>
              <input
                className="input"
                value={config.playerName}
                onChange={(e) => setConfig({ ...config, playerName: e.target.value })}
                placeholder="例: megamiel"
                required
              />
            </div>

            {/* Server profile selector & add/delete */}
            <div className="profile-bar">
              <div className="profile-tabs">
                {config.profiles.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    className={`profile-tab ${p.id === activeProfile.id ? "active" : ""}`}
                    onClick={() => {
                      setConfig({ ...config, activeProfileId: p.id });
                      setInitSourceDir(p.serverDir);
                      setError("");
                      setNotice("");
                    }}
                  >
                    {p.name || p.githubRepo || "未設定"}
                  </button>
                ))}
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={handleAddProfile}
                  disabled={isBusy}
                >
                  <Plus size={13} />
                  サーバー追加
                </button>
              </div>
              {config.profiles.length > 1 && (
                <button
                  type="button"
                  className="icon-btn"
                  onClick={handleDeleteActiveProfile}
                  disabled={isBusy}
                  title="このサーバー設定を削除"
                >
                  <Trash2 size={14} />
                </button>
              )}
            </div>

            <form className="form-grid" onSubmit={handleSaveConfig}>
              <div className="field">
                <label>サーバー名（切り替えメニューに表示する名前）</label>
                <input
                  className="input"
                  value={activeProfile.name}
                  onChange={(e) => updateActiveProfile({ name: e.target.value })}
                  placeholder="例: Alex's Mod"
                  required
                />
              </div>

              <div className="form-row-2">
                <div className="field">
                  <label>GitHub オーナー名</label>
                  <input
                    className="input"
                    value={activeProfile.githubOwner}
                    onChange={(e) => updateActiveProfile({ githubOwner: e.target.value })}
                    placeholder="megamiel"
                    required
                  />
                </div>
                <div className="field">
                  <label>リポジトリ名</label>
                  <input
                    className="input"
                    value={activeProfile.githubRepo}
                    onChange={(e) => updateActiveProfile({ githubRepo: e.target.value })}
                    placeholder="mc-alexs"
                    required
                  />
                </div>
              </div>

              <div className="field">
                <label>GitHub Fine-grained PAT（Contents: Read and write）</label>
                <input
                  className="input"
                  type="password"
                  value={activeProfile.githubToken}
                  onChange={(e) => updateActiveProfile({ githubToken: e.target.value })}
                  placeholder="github_pat_..."
                  required
                />
              </div>

              <div className="field">
                <label>サーバーデータ保存先フォルダ</label>
                <div className="input-row">
                  <input
                    className="input"
                    value={activeProfile.serverDir}
                    onChange={(e) => updateActiveProfile({ serverDir: e.target.value })}
                    required
                  />
                  <button
                    type="button"
                    className="btn"
                    onClick={() => handlePickFolder("serverDir")}
                  >
                    <FolderOpen size={14} />
                    参照
                  </button>
                </div>
              </div>

              <div className="form-row-3">
                <div className="field">
                  <label>割当メモリ (GB)</label>
                  <input
                    className="input"
                    type="number"
                    min={2}
                    max={32}
                    value={activeProfile.javaRamGb}
                    onChange={(e) =>
                      updateActiveProfile({ javaRamGb: Number(e.target.value) || 4 })
                    }
                  />
                </div>
                <div className="field">
                  <label>バックアップ世代数</label>
                  <input
                    className="input"
                    type="number"
                    min={1}
                    max={20}
                    value={activeProfile.maxBackups}
                    onChange={(e) =>
                      updateActiveProfile({ maxBackups: Number(e.target.value) || 5 })
                    }
                  />
                </div>
                <div className="field">
                  <label>分割サイズ (MB)</label>
                  <input
                    className="input"
                    type="number"
                    min={100}
                    max={1900}
                    value={activeProfile.splitSizeMb}
                    onChange={(e) =>
                      updateActiveProfile({ splitSizeMb: Number(e.target.value) || 1500 })
                    }
                  />
                </div>
              </div>

              <div className="actions-row" style={{ marginTop: 4 }}>
                <button type="submit" className="btn btn-primary" disabled={isBusy}>
                  保存して戻る
                </button>
                <button
                  type="button"
                  className="btn"
                  onClick={handleTestConnection}
                  disabled={isBusy}
                >
                  接続テスト
                </button>
              </div>
            </form>

            <div className="divider" />

            <div className="form-grid">
              <div className="section-heading">初回アップロード（管理者向け）</div>
              <div className="field">
                <label>既存のサーバーフォルダ（例: D:\minecraft-servers\alexs）</label>
                <div className="input-row">
                  <input
                    className="input"
                    value={initSourceDir}
                    onChange={(e) => setInitSourceDir(e.target.value)}
                    placeholder="D:\minecraft-servers\alexs"
                  />
                  <button
                    type="button"
                    className="btn"
                    onClick={() => handlePickFolder("initSource")}
                  >
                    <FolderOpen size={14} />
                    参照
                  </button>
                </div>
              </div>

              <div className="checkbox-row">
                <label>
                  <input
                    type="checkbox"
                    checked={uploadBase}
                    onChange={(e) => setUploadBase(e.target.checked)}
                  />
                  サーバー本体・Mod (libraries, mods, config)
                </label>
                <label>
                  <input
                    type="checkbox"
                    checked={uploadWorld}
                    onChange={(e) => setUploadWorld(e.target.checked)}
                  />
                  ワールドデータ (world)
                </label>
              </div>

              <div className="actions-row">
                <button
                  type="button"
                  className="btn"
                  onClick={handleInitialUpload}
                  disabled={isBusy || (!uploadBase && !uploadWorld) || !initSourceDir.trim()}
                >
                  <Upload size={14} />
                  GitHub Releases へアップロード
                </button>
              </div>
            </div>
          </div>
        )}
      </main>

      {closePrompt && (
        <div className="modal-backdrop">
          <div className="modal">
            <div className="modal-title">サーバーが稼働中です</div>
            <div className="modal-body">
              ワールドデータを保存して安全に停止してからアプリを終了しますか？
            </div>
            <div className="modal-actions">
              <button className="btn" onClick={() => setClosePrompt(false)}>
                キャンセル
              </button>
              <button
                className="btn btn-danger"
                style={{ minWidth: "auto", height: 36 }}
                onClick={() => handleStopAndSave(true)}
              >
                停止して保存・終了
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
