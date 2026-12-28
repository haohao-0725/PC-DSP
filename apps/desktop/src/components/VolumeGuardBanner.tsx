import { ShieldAlert, Check, Unlock } from 'lucide-react';
import type { SwitchGuardDecision } from '../lib/types';

interface VolumeGuardBannerProps {
  decision: SwitchGuardDecision | null;
  onRelease: () => void;
  onKeepAsTrim: () => void;
}

export function VolumeGuardBanner({
  decision,
  onRelease,
  onKeepAsTrim,
}: VolumeGuardBannerProps) {
  if (!decision || !decision.triggered) return null;

  return (
    <div
      role="status"
      aria-live="polite"
      className="shrink-0 bg-[#f59e0b]/12 border-b border-[#f59e0b]/40 px-4 py-2 flex items-center justify-between gap-4 text-xs"
    >
      <div className="flex items-center gap-2.5 min-w-0">
        <ShieldAlert className="w-4 h-4 text-[#f59e0b] shrink-0" strokeWidth={2} />
        <span className="font-medium text-[#fde68a]">切換音量保護已啟用</span>
        <span className="text-[#eceff4]/90 truncate">{decision.reason}</span>
        <span className="font-mono-num px-1.5 py-0.5 rounded bg-[#0d0f12] border border-[#f59e0b]/35 text-[#f59e0b] shrink-0">
          暫時衰減 {decision.temporaryAttenuationDb.toFixed(1)} dB
        </span>
      </div>

      <div className="flex items-center gap-2 shrink-0">
        <button
          type="button"
          onClick={onKeepAsTrim}
          className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.16)] text-[#eceff4] transition-colors cursor-pointer"
        >
          <Check className="w-3.5 h-3.5 text-[#34c77b]" />
          <span>保留為此檔輸出微調</span>
        </button>
        <button
          type="button"
          onClick={onRelease}
          className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#f59e0b]/20 hover:bg-[#f59e0b]/30 border border-[#f59e0b]/50 text-[#fde68a] font-medium transition-colors cursor-pointer"
        >
          <Unlock className="w-3.5 h-3.5" />
          <span>已確認旋鈕，平滑解除</span>
        </button>
      </div>
    </div>
  );
}
