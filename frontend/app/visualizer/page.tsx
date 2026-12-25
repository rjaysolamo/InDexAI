import AppHeader from "@/components/AppHeader";
import UnifiedVisualizer from "@/components/UnifiedVisualizer";

export default function VisualizerPage() {
  return (
    <main>
      <AppHeader subtitle="Unified visualizer" showSearch={false} />
      <div className="page-content space-y-6">
        <div className="page-heading">
          <div>
            <p className="eyebrow">MULTI-CHAIN INVESTIGATION</p>
            <h1>Unified visualizer</h1>
            <p>Explore returned on-chain evidence through one chain-aware canvas.</p>
          </div>
        </div>
        <UnifiedVisualizer />
      </div>
    </main>
  );
}
