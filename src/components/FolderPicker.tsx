import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, X } from "lucide-react";

interface FolderPickerProps {
  value: string;
  onChange: (path: string) => void;
  clearable?: boolean;
  disabled?: boolean;
}

export function FolderPicker({
  value,
  onChange,
  clearable = false,
  disabled = false,
}: FolderPickerProps) {
  async function handlePick() {
    if (disabled) return;
    const selected = await open({
      directory: true,
      multiple: false,
      title: "フォルダを選択",
    });
    if (typeof selected === "string") {
      onChange(selected);
    }
  }

  return (
    <div className="folder-picker-row">
      <button
        type="button"
        className={`folder-picker ${value ? "has-value" : ""}`}
        onClick={handlePick}
        disabled={disabled}
        title={value || "フォルダを選択"}
      >
        <FolderOpen size={14} className="folder-picker-icon" />
        <span className="folder-picker-text">
          {value || "フォルダを選択..."}
        </span>
      </button>
      {clearable && value && (
        <button
          type="button"
          className="icon-btn"
          onClick={() => onChange("")}
          disabled={disabled}
          title="クリア"
        >
          <X size={14} />
        </button>
      )}
    </div>
  );
}
