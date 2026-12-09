import { ArrowDownToLine, Plus, Server, Settings, User } from "lucide-react";
import type { ServerProfile } from "../types";

interface SidebarProps {
  profiles: ServerProfile[];
  activeProfileId: string;
  playerName: string;
  hamachiIp: string | null;
  activeState: "idle" | "busy" | "hosting" | "remote-online";
  disabled: boolean;
  updateVersion: string | null;
  updatingPercent: number | null;
  onSelectProfile: (id: string) => void;
  onOpenAddModal: () => void;
  onOpenProfileModal: () => void;
  onInstallUpdate: () => void;
}

export function Sidebar({
  profiles,
  activeProfileId,
  playerName,
  hamachiIp,
  activeState,
  disabled,
  updateVersion,
  updatingPercent,
  onSelectProfile,
  onOpenAddModal,
  onOpenProfileModal,
  onInstallUpdate,
}: SidebarProps) {
  return (
    <aside className="sidebar">
      <div className="sidebar-brand">
        <Server size={15} />
        <span>MineServerCraft</span>
      </div>

      <div className="sidebar-section-label">サーバー</div>

      <nav className="server-list">
        {profiles.map((p) => {
          const isActive = p.id === activeProfileId;
          const dotClass = isActive
            ? activeState === "busy"
              ? "busy"
              : activeState === "hosting" || activeState === "remote-online"
                ? "online"
                : ""
            : "";

          return (
            <button
              key={p.id}
              type="button"
              className={`server-item ${isActive ? "active" : ""}`}
              onClick={() => onSelectProfile(p.id)}
              disabled={disabled && !isActive}
              title={p.name || p.githubRepo || "未設定"}
            >
              <span className={`dot dot-sm ${dotClass}`} />
              <span className="server-item-name">
                {p.name || p.githubRepo || "未設定"}
              </span>
            </button>
          );
        })}
      </nav>

      <div className="sidebar-add">
        <button
          type="button"
          className="btn-add-server"
          onClick={onOpenAddModal}
          disabled={disabled}
        >
          <Plus size={14} />
          <span>サーバーを追加</span>
        </button>
      </div>

      <div className="sidebar-footer">
        {updateVersion && (
          <button
            type="button"
            className="update-row"
            onClick={onInstallUpdate}
            disabled={disabled}
            title={`v${updateVersion} へ更新`}
          >
            <ArrowDownToLine size={13} className="update-icon" />
            <span className="player-name">
              {updatingPercent !== null
                ? `更新中 ${updatingPercent}%`
                : `v${updateVersion} に更新`}
            </span>
          </button>
        )}

        <div className="env-row" title={hamachiIp ? `Hamachi: ${hamachiIp}` : "Hamachi 未検出"}>
          <span className={`dot dot-xs ${hamachiIp ? "online" : ""}`} />
          <span className="env-text mono">
            {hamachiIp ?? "Hamachi 未検出"}
          </span>
        </div>

        <button
          type="button"
          className="player-row"
          onClick={onOpenProfileModal}
          disabled={disabled}
          title="プロフィール設定"
        >
          <User size={13} className="player-icon" />
          <span className="player-name">
            {playerName.trim() || "表示名を設定"}
          </span>
          <Settings size={13} className="player-edit-icon" />
        </button>
      </div>
    </aside>
  );
}
