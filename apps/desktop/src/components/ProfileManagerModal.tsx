import { useState } from 'react';
import { Check, Copy, Download, Edit3, Plus, Trash2, Upload, X } from 'lucide-react';
import type { OutputGroup, Profile } from '../lib/types';
import { profileGroupLabel, profileIcon } from './TopHardwareBar';

interface ProfileManagerModalProps {
  profiles: Profile[];
  activeProfileId: string;
  onClose: () => void;
  onCreate: (
    name: string,
    outputGroup: OutputGroup,
    template: 'daily_monitor' | 'clean' | 'diy_speaker' | 'headphones' | 'tube_nam',
  ) => Promise<void>;
  onRename: (profileId: string, newName: string, outputGroup: OutputGroup) => Promise<void>;
  onDuplicate: (profileId: string, newName: string) => Promise<void>;
  onDelete: (profileId: string) => Promise<void>;
  onExportPcdsp: (profileId: string, profileName: string) => Promise<void>;
  onImportPcdsp: () => Promise<void>;
  onSelect: (profileId: string) => Promise<void>;
}

export function ProfileManagerModal({
  profiles,
  activeProfileId,
  onClose,
  onCreate,
  onRename,
  onDuplicate,
  onDelete,
  onExportPcdsp,
  onImportPcdsp,
  onSelect,
}: ProfileManagerModalProps) {
  const [newName, setNewName] = useState('');
  const [newGroup, setNewGroup] = useState<OutputGroup>('speakers');
  const [newTemplate, setNewTemplate] = useState<
    'daily_monitor' | 'clean' | 'diy_speaker' | 'headphones' | 'tube_nam'
  >('daily_monitor');
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState('');
  const [editGroup, setEditGroup] = useState<OutputGroup>('speakers');
  const [busy, setBusy] = useState(false);

  const handleCreate = async () => {
    if (!newName.trim() || busy) return;
    setBusy(true);
    try {
      await onCreate(newName.trim(), newGroup, newTemplate);
      setNewName('');
    } finally {
      setBusy(false);
    }
  };

  const handleSaveRename = async (id: string) => {
    if (!editName.trim() || busy) return;
    setBusy(true);
    try {
      await onRename(id, editName.trim(), editGroup);
      setEditingId(null);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      className="fixed inset-0 bg-black/70 z-50 flex items-center justify-center p-4"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="w-full max-w-2xl bg-[#14171c] border border-[rgba(236,239,244,0.16)] rounded-lg shadow-2xl overflow-hidden flex flex-col max-h-[85vh]">
        {/* Header */}
        <div className="px-4 py-3 bg-[#0d0f12] border-b border-[rgba(236,239,244,0.1)] flex items-center justify-between">
          <div>
            <h2 className="text-sm font-semibold text-[#eceff4]">音效預設管理（自訂與切換）</h2>
            <p className="text-[11px] text-[#a0a8b4]">
              可為不同喇叭、耳機或欣賞風格建立獨立預設；切換群組時會自動啟用切換音量保護。
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="關閉預設管理視窗"
            className="p-1.5 rounded text-[#a0a8b4] hover:text-[#eceff4] hover:bg-[#20242b] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-4 overflow-y-auto text-xs">
          {/* Create New Custom Preset */}
          <div className="bg-[#171a1f] border border-[rgba(236,239,244,0.1)] rounded p-3 space-y-3">
            <div className="font-medium text-[#38bdf8] flex items-center gap-1.5">
              <Plus className="w-3.5 h-3.5" />
              <span>新增自訂預設</span>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-3 gap-2.5">
              <label className="space-y-1">
                <span className="text-[11px] text-[#a0a8b4]">預設名稱</span>
                <input
                  type="text"
                  placeholder="例如：HD650 耳機、深夜溫潤"
                  value={newName}
                  onChange={(e) => setNewName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') void handleCreate();
                  }}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2.5 py-1.5 text-xs text-[#eceff4]"
                />
              </label>

              <label className="space-y-1">
                <span className="text-[11px] text-[#a0a8b4]">輸出裝置類型（音量保護依據）</span>
                <select
                  value={newGroup}
                  onChange={(e) => setNewGroup(e.target.value as OutputGroup)}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2 py-1.5 text-xs text-[#eceff4]"
                >
                  <option value="speakers">監聽喇叭 (Speakers)</option>
                  <option value="headphones">耳機 (Headphones)</option>
                  <option value="lineOut">Line 輸出</option>
                  <option value="paSystem">PA 現場系統</option>
                </select>
              </label>

              <label className="space-y-1">
                <span className="text-[11px] text-[#a0a8b4]">起始路由範本</span>
                <select
                  value={newTemplate}
                  onChange={(e) =>
                    setNewTemplate(
                      e.target.value as
                        | 'daily_monitor'
                        | 'clean'
                        | 'diy_speaker'
                        | 'headphones'
                        | 'tube_nam',
                    )
                  }
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2 py-1.5 text-xs text-[#eceff4]"
                >
                  <option value="daily_monitor">我的桌面監聽（校正 + 可切真空管 + 低頻厚度）</option>
                  <option value="clean">標準 EQ 路由（乾淨空白）</option>
                  <option value="diy_speaker">DIY 密封箱低頻延伸（LT40 + 校正）</option>
                  <option value="headphones">耳機 Harman 參考</option>
                  <option value="tube_nam">真空管 NAM 並列染色（預設開啟）</option>
                </select>
              </label>
            </div>

            <div className="flex justify-end">
              <button
                type="button"
                disabled={!newName.trim() || busy}
                onClick={() => void handleCreate()}
                className="flex items-center gap-1.5 px-3.5 py-1.5 rounded bg-[#38bdf8] text-[#0d0f12] font-semibold hover:bg-[#2ea8d6] disabled:opacity-40 cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>建立並套用此預設</span>
              </button>
            </div>
          </div>

          {/* Existing Presets List */}
          <div className="space-y-2">
            <div className="flex items-center justify-between gap-2">
              <div className="text-[11px] font-medium text-[#a0a8b4]">
                已儲存的預設（共 {profiles.length} 組）· 可跨 Windows / macOS 匯出匯入 `.pcdsp`
              </div>
              <button
                type="button"
                onClick={() => void onImportPcdsp()}
                className="flex items-center gap-1.5 px-2.5 py-1 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[#38bdf8]/40 text-[#38bdf8] font-medium cursor-pointer"
              >
                <Upload className="w-3.5 h-3.5" />
                <span>匯入預設 (.pcdsp)</span>
              </button>
            </div>
            <div className="space-y-1.5">
              {profiles.map((p) => {
                const isActive = p.id === activeProfileId;
                const isEditing = editingId === p.id;
                return (
                  <div
                    key={p.id}
                    className={`flex items-center justify-between gap-2 px-3 py-2 rounded border ${
                      isActive
                        ? 'bg-[#20242b] border-[#38bdf8]/40'
                        : 'bg-[#171a1f] border-[rgba(236,239,244,0.08)]'
                    }`}
                  >
                    {isEditing ? (
                      <div className="flex-1 flex items-center gap-2">
                        <input
                          type="text"
                          value={editName}
                          onChange={(e) => setEditName(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter') void handleSaveRename(p.id);
                            if (e.key === 'Escape') setEditingId(null);
                          }}
                          className="flex-1 bg-[#0d0f12] border border-[#38bdf8]/50 rounded px-2 py-1 text-xs"
                        />
                        <select
                          value={editGroup}
                          onChange={(e) => setEditGroup(e.target.value as OutputGroup)}
                          className="bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2 py-1 text-xs"
                        >
                          <option value="speakers">喇叭</option>
                          <option value="headphones">耳機</option>
                          <option value="lineOut">Line</option>
                          <option value="paSystem">PA</option>
                        </select>
                        <button
                          type="button"
                          onClick={() => void handleSaveRename(p.id)}
                          className="p-1.5 rounded bg-[#34c77b]/20 text-[#34c77b] hover:bg-[#34c77b]/30 cursor-pointer"
                          title="儲存名稱"
                        >
                          <Check className="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => setEditingId(null)}
                          className="p-1.5 rounded text-[#a0a8b4] hover:bg-[#121418] cursor-pointer"
                          title="取消"
                        >
                          <X className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    ) : (
                      <>
                        <button
                          type="button"
                          onClick={() => void onSelect(p.id)}
                          className="flex-1 flex items-center gap-2.5 text-left min-w-0 cursor-pointer"
                        >
                          <span className={isActive ? 'text-[#38bdf8]' : 'text-[#a0a8b4]'}>
                            {profileIcon(p.outputGroup)}
                          </span>
                          <div className="min-w-0">
                            <div className="flex items-center gap-2">
                              <span
                                className={`font-medium truncate ${
                                  isActive ? 'text-[#38bdf8]' : 'text-[#eceff4]'
                                }`}
                              >
                                {p.name}
                              </span>
                              {isActive && (
                                <span className="text-[10px] px-1.5 py-0.5 rounded bg-[#38bdf8]/15 text-[#38bdf8]">
                                  套用中
                                </span>
                              )}
                            </div>
                            <div className="text-[10px] text-[#737c8a]">
                              {profileGroupLabel(p.outputGroup)} · {p.graph.nodes.length - 2} 個效果節點
                            </div>
                          </div>
                        </button>

                        <div className="flex items-center gap-1 shrink-0">
                          <button
                            type="button"
                            onClick={() => void onExportPcdsp(p.id, p.name)}
                            title="匯出完整預設與校正結果 (.pcdsp) 供其他電腦使用"
                            className="p-1.5 rounded text-[#38bdf8] hover:bg-[#38bdf8]/15 cursor-pointer"
                          >
                            <Download className="w-3.5 h-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setEditingId(p.id);
                              setEditName(p.name);
                              setEditGroup(p.outputGroup);
                            }}
                            title="重新命名或變更類型"
                            className="p-1.5 rounded text-[#a0a8b4] hover:text-[#eceff4] hover:bg-[#121418] cursor-pointer"
                          >
                            <Edit3 className="w-3.5 h-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => void onDuplicate(p.id, `${p.name} (複本)`)}
                            title="複製此預設"
                            className="p-1.5 rounded text-[#a0a8b4] hover:text-[#eceff4] hover:bg-[#121418] cursor-pointer"
                          >
                            <Copy className="w-3.5 h-3.5" />
                          </button>
                          <button
                            type="button"
                            disabled={profiles.length <= 1}
                            onClick={() => void onDelete(p.id)}
                            title={profiles.length <= 1 ? '至少需保留一組預設' : '刪除此預設'}
                            className="p-1.5 rounded text-[#737c8a] hover:text-[#e5484d] hover:bg-[#e5484d]/15 disabled:opacity-30 cursor-pointer"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      </>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
