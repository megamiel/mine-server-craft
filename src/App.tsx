import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { Sidebar } from "./components/Sidebar";
import { ServerMain } from "./components/ServerMain";
import { ServerSettingsModal, type SettingsTab } from "./components/ServerSettingsModal";
import { AddServerModal } from "./components/AddServerModal";
import { InviteModal } from "./components/InviteModal";
import { UserProfileModal } from "./components/UserProfileModal";
import type {
  AppConfig,
  ProgressEvent,
  RemoteStatusSnapshot,
  RuntimeSnapshot,
  ServerProfile,
} from "./types";
import "./App.css";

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

function isBrandNewConfig(cfg: AppConfig | null): boolean {
  if (!cfg || cfg.profiles.length !== 1) return false;
  const p = cfg.profiles[0];
  return (
    p.githubOwner.trim() === "" &&
    p.githubRepo.trim() === "" &&
    p.githubToken.trim() === ""
  );
}

export default function App() {
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [remote, setRemote] = useState<RemoteStatusSnapshot | null>(null);
  const [phase, setPhase] = useState<string>("idle");
  const [activeAddress, setActiveAddress] = useState<string>("");
  const [progress, setProgress] = useState<ProgressEvent | null>(null);
  const [logs, setLogs] = useState<string[]>([]);
  const [logSeq, setLogSeq] = useState<number>(0);
  const [error, setError] = useState<string>("");
  const [notice, setNotice] = useState<string>("");
  const [refreshing, setRefreshing] = useState(false);
  const [hamachiIp, setHamachiIp] = useState<string | null>(null);
  const [availableUpdate, setAvailableUpdate] = useState<Update | null>(null);
  const [updatingPercent, setUpdatingPercent] = useState<number | null>(null);
  const [showUpdateModal, setShowUpdateModal] = useState(false);

  // Modals
  const [settingsModal, setSettingsModal] = useState<SettingsTab | null>(null);
  const [showAddModal, setShowAddModal] = useState(false);
  const [showProfileModal, setShowProfileModal] = useState(false);
  const [inviteCode, setInviteCode] = useState<string | null>(null);
  const [closePrompt, setClosePrompt] = useState(false);

  const activeProfile = getActiveProfile(config);
  const isConfigured = isProfileConfigured(config, activeProfile);
  const isBusy = phase === "starting" || phase === "stopping" || phase === "uploading";
  const isSelfHosting = phase === "running";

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

  useEffect(() => {
    let unlistenProgress: (() => void) | undefined;
    let unlistenLog: (() => void) | undefined;
    let unlistenClose: (() => void) | undefined;

    (async () => {
      try {
        const cfg = await invoke<AppConfig>("get_config");
        setConfig(cfg);

        const rt = await invoke<RuntimeSnapshot>("get_runtime_snapshot");
        setPhase(rt.phase);
        setActiveAddress(rt.activeAddress);
        setLogs(rt.logs);
        setLogSeq(rt.logs.length);

        const ip = await invoke<string | null>("detect_hamachi");
        setHamachiIp(ip);

        const prof = getActiveProfile(cfg);
        if (isProfileConfigured(cfg, prof)) {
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
        setLogSeq((prev) => prev + 1);
      });

      unlistenClose = await listen<string>("close-requested", (ev) => {
        if (ev.payload === "running") {
          setClosePrompt(true);
        } else {
          setNotice("同期処理が完了するまでお待ちください。");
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
    let active = true;
    const pollHamachi = async () => {
      try {
        const ip = await invoke<string | null>("detect_hamachi");
        if (active) {
          setHamachiIp((prev) => (prev === ip ? prev : ip));
        }
      } catch {
        // ignore transient errors
      }
    };

    const timer = window.setInterval(pollHamachi, 5000);
    window.addEventListener("focus", pollHamachi);

    return () => {
      active = false;
      window.clearInterval(timer);
      window.removeEventListener("focus", pollHamachi);
    };
  }, []);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const update = await check();
        if (active && update) {
          setAvailableUpdate(update);
          setShowUpdateModal(true);
        }
      } catch {
        // ignore when offline or no release is published yet
      }
    })();
    return () => {
      active = false;
    };
  }, []);

  async function handleInstallUpdate() {
    if (!availableUpdate || updatingPercent !== null || isBusy || isSelfHosting) return;
    setError("");
    setUpdatingPercent(0);
    let downloaded = 0;
    let total = 0;
    try {
      await availableUpdate.downloadAndInstall((event) => {
        if (event.event === "Started") {
          total = event.data.contentLength ?? 0;
          setUpdatingPercent(0);
        } else if (event.event === "Progress") {
          downloaded += event.data.chunkLength;
          if (total > 0) {
            setUpdatingPercent(Math.min(100, Math.round((downloaded / total) * 100)));
          }
        } else if (event.event === "Finished") {
          setUpdatingPercent(100);
        }
      });
      await relaunch();
    } catch (e) {
      setUpdatingPercent(null);
      setShowUpdateModal(false);
      setError(`アップデートに失敗しました: ${String(e)}`);
    }
  }

  async function handleSelectProfile(profileId: string) {
    if (!config || isBusy || isSelfHosting || profileId === config.activeProfileId) return;
    setError("");
    setNotice("");
    setRemote(null);
    try {
      const saved = await invoke<AppConfig>("save_config", {
        cfg: { ...config, activeProfileId: profileId },
      });
      setConfig(saved);
      const nextProf = getActiveProfile(saved);
      if (isProfileConfigured(saved, nextProf)) {
        await refreshStatus();
      }
    } catch (e) {
      setError(String(e));
    }
  }

  async function handleSaveUserProfile(playerName: string, javaRamGb: number) {
    if (!config) return;
    setError("");
    setNotice("");
    const saved = await invoke<AppConfig>("save_config", {
      cfg: { ...config, playerName, javaRamGb },
    });
    setConfig(saved);
    const prof = getActiveProfile(saved);
    if (isProfileConfigured(saved, prof)) {
      await refreshStatus();
    }
  }

  async function handleImportInvite(code: string, playerName: string) {
    setError("");
    setNotice("");
    const saved = await invoke<AppConfig>("import_invite_code", {
      code,
      playerName: playerName || null,
    });
    setConfig(saved);
    setRemote(null);
    const nextProf = getActiveProfile(saved);
    if (isProfileConfigured(saved, nextProf)) {
      await refreshStatus();
    }
  }

  async function handleCreateManual(data: {
    playerName: string;
    name: string;
    githubOwner: string;
    githubRepo: string;
    githubToken: string;
    initialUploadDir: string;
  }) {
    if (!config) return;
    setError("");
    setNotice("");

    let nextCfg: AppConfig;
    if (isBrandNewConfig(config)) {
      const first = {
        ...config.profiles[0],
        name: data.name,
        githubOwner: data.githubOwner,
        githubRepo: data.githubRepo,
        githubToken: data.githubToken,
      };
      nextCfg = {
        ...config,
        playerName: data.playerName,
        activeProfileId: first.id,
        profiles: [first],
      };
    } else {
      const template = await invoke<ServerProfile>("new_profile_template", {
        index: config.profiles.length + 1,
      });
      const created: ServerProfile = {
        ...template,
        name: data.name,
        githubOwner: data.githubOwner,
        githubRepo: data.githubRepo,
        githubToken: data.githubToken,
      };
      nextCfg = {
        ...config,
        playerName: data.playerName || config.playerName,
        activeProfileId: created.id,
        profiles: [...config.profiles, created],
      };
    }

    const saved = await invoke<AppConfig>("save_config", { cfg: nextCfg });
    setConfig(saved);
    setRemote(null);
    setShowAddModal(false);

    if (data.initialUploadDir.trim()) {
      setPhase("uploading");
      setProgress({ phase: "uploading", percent: 2, message: "アップロード準備中..." });
      try {
        const msg = await invoke<string>("upload_initial_server", {
          sourceDir: data.initialUploadDir.trim(),
          uploadBase: true,
          uploadWorld: true,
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
      return;
    }

    const nextProf = getActiveProfile(saved);
    if (isProfileConfigured(saved, nextProf)) {
      await refreshStatus();
    }
  }

  async function handleSaveProfile(
    updated: ServerProfile,
    discordWebhookUrl: string,
    discordChanged: boolean
  ) {
    if (!config) return;
    setError("");
    setNotice("");
    const nextCfg: AppConfig = {
      ...config,
      profiles: config.profiles.map((p) => (p.id === updated.id ? updated : p)),
    };
    const saved = await invoke<AppConfig>("save_config", { cfg: nextCfg });
    setConfig(saved);
    if (discordChanged) {
      await invoke("save_discord_webhook", { webhookUrl: discordWebhookUrl });
    }
    setNotice("設定を保存しました");
    const prof = getActiveProfile(saved);
    if (isProfileConfigured(saved, prof)) {
      await refreshStatus();
    }
  }

  async function handleDeleteActiveProfile() {
    if (!config || !activeProfile) return;
    setError("");
    setNotice("");
    const remaining = config.profiles.filter((p) => p.id !== activeProfile.id);
    const nextCfg: AppConfig = {
      ...config,
      activeProfileId: remaining[0]?.id ?? "",
      profiles: remaining,
    };
    try {
      const saved = await invoke<AppConfig>("save_config", { cfg: nextCfg });
      setConfig(saved);
      setRemote(null);
      const nextProf = getActiveProfile(saved);
      if (isProfileConfigured(saved, nextProf)) {
        await refreshStatus();
      }
    } catch (e) {
      setError(String(e));
    }
  }

  async function handleDirectInitialUpload(sourceDir: string) {
    if (!config || !sourceDir.trim()) return;
    setError("");
    setNotice("");
    setPhase("uploading");
    setProgress({ phase: "uploading", percent: 2, message: "アップロード準備中..." });
    try {
      const msg = await invoke<string>("upload_initial_server", {
        sourceDir: sourceDir.trim(),
        uploadBase: true,
        uploadWorld: true,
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

  async function handleStart() {
    setError("");
    setNotice("");
    setLogs([]);
    setLogSeq(0);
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
      setNotice("ワールドを保存しました");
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
      setNotice("ロックを解除しました");
      await refreshStatus();
    } catch (e) {
      setError(String(e));
    }
  }

  async function handleSendCommand(command: string) {
    try {
      await invoke("send_server_command", { command });
    } catch (e) {
      setError(String(e));
    }
  }

  async function handleOpenInvite() {
    if (!activeProfile) return;
    setError("");
    setNotice("");
    try {
      const code = await invoke<string>("export_invite_code", {
        name: activeProfile.name,
        owner: activeProfile.githubOwner,
        repo: activeProfile.githubRepo,
        token: activeProfile.githubToken,
      });
      setInviteCode(code);
    } catch (e) {
      setError(String(e));
    }
  }

  if (!config) {
    return <div className="app-shell" />;
  }

  if (isBrandNewConfig(config)) {
    return (
      <AddServerModal
        currentPlayerName={config.playerName}
        isOnboarding
        onImportInvite={handleImportInvite}
        onCreateManual={handleCreateManual}
      />
    );
  }

  const activeState = isBusy
    ? "busy"
    : isSelfHosting
      ? "hosting"
      : remote?.status.status === "online"
        ? "remote-online"
        : "idle";

  return (
    <div className="app-shell">
      <Sidebar
        profiles={config.profiles}
        activeProfileId={config.activeProfileId}
        playerName={config.playerName}
        hamachiIp={hamachiIp}
        activeState={activeState}
        disabled={isBusy || isSelfHosting || updatingPercent !== null}
        updateVersion={availableUpdate?.version ?? null}
        updatingPercent={updatingPercent}
        onSelectProfile={handleSelectProfile}
        onOpenAddModal={() => setShowAddModal(true)}
        onOpenProfileModal={() => setShowProfileModal(true)}
        onInstallUpdate={() => setShowUpdateModal(true)}
      />

      {activeProfile && (
        <ServerMain
          profile={activeProfile}
          playerName={config.playerName}
          remote={remote}
          phase={phase}
          activeAddress={activeAddress}
          hamachiIp={hamachiIp}
          progress={progress}
          logs={logs}
          logSeq={logSeq}
          error={error}
          notice={notice}
          refreshing={refreshing}
          isConfigured={isConfigured}
          onRefresh={refreshStatus}
          onStart={handleStart}
          onStopAndSave={() => handleStopAndSave(false)}
          onForceUnlock={handleForceUnlock}
          onSendCommand={handleSendCommand}
          onOpenInvite={handleOpenInvite}
          onOpenSettings={(t = "general") => setSettingsModal(t)}
          onDirectInitialUpload={handleDirectInitialUpload}
        />
      )}

      {settingsModal && activeProfile && (
        <ServerSettingsModal
          profile={activeProfile}
          discordWebhookUrl={remote?.status.discordWebhookUrl ?? ""}
          initialTab={settingsModal}
          isBusy={isBusy}
          onClose={() => setSettingsModal(null)}
          onSave={handleSaveProfile}
          onDelete={handleDeleteActiveProfile}
        />
      )}

      {showAddModal && (
        <AddServerModal
          currentPlayerName={config.playerName}
          onClose={() => setShowAddModal(false)}
          onImportInvite={handleImportInvite}
          onCreateManual={handleCreateManual}
        />
      )}

      {showProfileModal && (
        <UserProfileModal
          playerName={config.playerName}
          javaRamGb={config.javaRamGb}
          onClose={() => setShowProfileModal(false)}
          onSave={handleSaveUserProfile}
        />
      )}

      {inviteCode && activeProfile && (
        <InviteModal
          serverName={activeProfile.name || activeProfile.githubRepo}
          code={inviteCode}
          onClose={() => setInviteCode(null)}
        />
      )}

      {showUpdateModal && availableUpdate && !isBusy && !isSelfHosting && (
        <div
          className="modal-backdrop"
          onClick={() => {
            if (updatingPercent === null) setShowUpdateModal(false);
          }}
        >
          <div className="modal" onClick={(e) => e.stopPropagation()}>
            <div className="modal-title">v{availableUpdate.version} が利用可能です</div>
            {updatingPercent !== null ? (
              <div className="progress-wrap">
                <div className="progress-track">
                  <div
                    className="progress-fill"
                    style={{ width: `${updatingPercent}%` }}
                  />
                </div>
                <div className="progress-label">
                  <span>更新をダウンロード中...</span>
                  <span>{updatingPercent}%</span>
                </div>
              </div>
            ) : (
              <div className="modal-body">
                新しいバージョンに更新して再起動しますか？
              </div>
            )}
            <div className="modal-actions">
              <button
                type="button"
                className="btn"
                onClick={() => setShowUpdateModal(false)}
                disabled={updatingPercent !== null}
              >
                後で
              </button>
              <button
                type="button"
                className="btn btn-primary btn-modal-save"
                onClick={handleInstallUpdate}
                disabled={updatingPercent !== null}
              >
                {updatingPercent !== null ? "更新中..." : "今すぐ更新"}
              </button>
            </div>
          </div>
        </div>
      )}

      {closePrompt && (
        <div className="modal-backdrop">
          <div className="modal">
            <div className="modal-title">サーバーが稼働中です</div>
            <div className="modal-body">
              ワールドを保存して停止してから終了しますか？
            </div>
            <div className="modal-actions">
              <button className="btn" onClick={() => setClosePrompt(false)}>
                キャンセル
              </button>
              <button
                className="btn btn-danger btn-modal-save"
                onClick={() => handleStopAndSave(true)}
              >
                停止して終了
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
