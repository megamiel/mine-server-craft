export interface ServerProfile {
  id: string;
  name: string;
  githubOwner: string;
  githubRepo: string;
  githubToken: string;
  serverDir: string;
  javaRamGb: number;
  maxBackups: number;
  splitSizeMb: number;
  installedBaseTag: string;
}

export interface AppConfig {
  playerName: string;
  javaRamGb: number;
  activeProfileId: string;
  profiles: ServerProfile[];
}

export interface ServerStatus {
  status: "online" | "offline" | string;
  host: string;
  address: string;
  updatedAt: string;
  lastSavedBy: string;
  lastSavedAt: string;
  latestWorldTag: string;
  latestBaseTag: string;
  discordWebhookUrl: string;
}

export interface RemoteStatusSnapshot {
  status: ServerStatus;
  isStale: boolean;
  minutesSinceUpdate: number;
  hasBaseRelease: boolean;
  hasWorldRelease: boolean;
}

export interface ProgressEvent {
  phase: string;
  percent: number;
  message: string;
}

export interface RuntimeSnapshot {
  phase: "idle" | "starting" | "running" | "stopping" | "uploading" | string;
  activeAddress: string;
  logs: string[];
}
