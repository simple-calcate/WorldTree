import { AssistantChatView } from './components/AssistantChat/AssistantChatView';
import { ExportPanelView } from './components/ExportPanel/ExportPanelView';
import { GraphWorkbench } from './components/GraphView/GraphWorkbench';
import { LogicLibraryView } from './components/LogicLibrary/LogicLibraryView';
import { RedLinkPoolView } from './components/RedLinkPool/RedLinkPoolView';
import { SubmitContributionModal } from './components/SubmitModal/SubmitContributionModal';
import { TopBar } from './components/TopBar';
import { useCorpusStore } from './store/useCorpusStore';

export default function App() {
  const activeTab = useCorpusStore((s) => s.activeTab);

  return (
    <div className="h-screen w-screen flex flex-col overflow-hidden bg-slate-50 text-slate-900">
      <TopBar />

      <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
        {activeTab === 'graph' && <GraphWorkbench />}
        {activeTab === 'redlinks' && <RedLinkPoolView />}
        {activeTab === 'logic' && <LogicLibraryView />}
        {activeTab === 'chat' && <AssistantChatView />}
        {activeTab === 'export' && <ExportPanelView />}
      </div>

      <SubmitContributionModal />
    </div>
  );
}
