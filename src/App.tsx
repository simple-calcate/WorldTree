import { AlertTriangle, X } from 'lucide-react';
import { useEffect } from 'react';
import { AssistantChatView } from './components/AssistantChat/AssistantChatView';
import { ExportPanelView } from './components/ExportPanel/ExportPanelView';
import { GraphWorkbench } from './components/GraphView/GraphWorkbench';
import { LogicLibraryView } from './components/LogicLibrary/LogicLibraryView';
import { RedLinkPoolView } from './components/RedLinkPool/RedLinkPoolView';
import { SubmitContributionModal } from './components/SubmitModal/SubmitContributionModal';
import { MobileBottomNav, TopBar } from './components/TopBar';
import { useCorpusStore } from './store/useCorpusStore';

export default function App() {
  const activeTab = useCorpusStore((s) => s.activeTab);
  const hydrateWorkspace = useCorpusStore((s) => s.hydrateWorkspace);
  const lastBridgeError = useCorpusStore((s) => s.lastBridgeError);
  const clearBridgeError = useCorpusStore((s) => s.clearBridgeError);

  useEffect(() => {
    const controller = new AbortController();
    hydrateWorkspace(controller.signal);
    return () => controller.abort();
  }, [hydrateWorkspace]);

  return (
    <div className="h-dvh w-full max-w-full flex flex-col overflow-hidden bg-[#f9f9ff] text-[#111c2d]">
      <TopBar />

      {lastBridgeError && (
        <div
          role="alert"
          className="shrink-0 bg-[#fff1f2] border-b border-[#be123c] text-[#be123c] px-3 sm:px-4 py-2 flex items-center justify-between gap-2 text-xs z-30"
        >
          <div className="flex items-center gap-2 min-w-0">
            <AlertTriangle className="w-4 h-4 shrink-0 text-[#ba1a1a]" />
            <span className="break-words">{lastBridgeError}</span>
          </div>
          <button
            type="button"
            onClick={clearBridgeError}
            aria-label="关闭同步错误提示"
            className="p-1 text-[#be123c] hover:bg-[#be123c]/10 rounded-[4px] shrink-0"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
        {activeTab === 'graph' && <GraphWorkbench />}
        {activeTab === 'redlinks' && <RedLinkPoolView />}
        {activeTab === 'logic' && <LogicLibraryView />}
        {activeTab === 'chat' && <AssistantChatView />}
        {activeTab === 'export' && <ExportPanelView />}
      </div>

      <MobileBottomNav />

      <SubmitContributionModal />
    </div>
  );
}
