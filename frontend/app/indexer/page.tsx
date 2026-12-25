import AppHeader from "@/components/AppHeader";
import IndexerTools from "@/components/IndexerTools";
export default function IndexerPage() {
  return (
    <main>
      <AppHeader subtitle="Indexer" />
      <div className="page-content">
        <div className="page-heading">
          <div>
            <p className="eyebrow">MULTI-CHAIN DATA</p>
            <h1>Indexer tools</h1>
            <p>Choose a blockchain to view its available indexing tools and capabilities.</p>
          </div>
        </div>
        <IndexerTools />
      </div>
    </main>
  );
}
