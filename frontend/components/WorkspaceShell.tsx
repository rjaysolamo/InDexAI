"use client";
import Link from "next/link";
import { usePathname } from "next/navigation";
import {
  useEffect,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import Icon, { type IconName } from "@/components/Icon";
import {
  WorkspaceProvider,
  useWorkspace,
} from "@/components/WorkspaceProvider";

const links: { href: string; title: string; icon: IconName }[] = [
  { href: "/", title: "Overview", icon: "grid" },
  { href: "/investigations", title: "Investigations", icon: "folder" },
  { href: "/activity", title: "Recent activity", icon: "clock" },
  { href: "/indexer", title: "Ethereum indexer", icon: "flow" },
  { href: "/chains", title: "Chains", icon: "globe" },
];
type Theme = "light" | "black" | "green";

function Shell({ children }: { children: ReactNode }) {
  const path = usePathname();
  const [open, setOpen] = useState(false);
  const [theme, setTheme] = useState<Theme>("light");

  useEffect(() => {
    const saved = window.localStorage.getItem("indexai.theme");
    const initialTheme: Theme =
      saved === "black" || saved === "green" || saved === "light"
        ? saved
        : "light";
    document.documentElement.dataset.theme = initialTheme;
  }, []);
function getStoredTheme(): Theme {
  try {
    const saved = window.localStorage.getItem("indexai.theme");
    return saved === "black" || saved === "green" || saved === "light"
      ? saved
      : "light";
  } catch {
    return "light";
  }
}

function getServerTheme(): Theme {
  return "light";
}

function subscribeToTheme(onStoreChange: () => void) {
  window.addEventListener("storage", onStoreChange);
  window.addEventListener("indexai-theme-change", onStoreChange);
  return () => {
    window.removeEventListener("storage", onStoreChange);
    window.removeEventListener("indexai-theme-change", onStoreChange);
  };
}

function Shell({ children }: { children: ReactNode }) {
  const path = usePathname();
  const [open, setOpen] = useState(false);
  const theme = useSyncExternalStore(
    subscribeToTheme,
    getStoredTheme,
    getServerTheme,
  );

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  function selectTheme(next: Theme) {
    setTheme(next);
    try {
      window.localStorage.setItem("indexai.theme", next);
    } catch {
      // Keep the current page usable when browser storage is unavailable.
    }
    document.documentElement.dataset.theme = next;
    window.dispatchEvent(new Event("indexai-theme-change"));
  }
  const { data, storageError } = useWorkspace();
  return (
    <div className="workspace">
      <a className="skip-link" href="#main-content">
        Skip to content
      </a>
      <div className="mobile-bar">
        <Link href="/" className="brand">
          InDex<span>AI</span>
        </Link>
        <button
          className="icon-button"
          aria-label="Toggle navigation"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        >
          <Icon name={open ? "close" : "menu"} />
        </button>
      </div>
      <aside className={`sidebar ${open ? "is-open" : ""}`}>
        <Link href="/" className="brand" onClick={() => setOpen(false)}>
          <span>
            InDex<span className="brand-ai">AI</span>
            <small>ON-CHAIN INTELLIGENCE</small>
          </span>
        </Link>
        <div className="theme-picker" role="group" aria-label="Color theme">
          <span className="theme-picker-label">APPEARANCE</span>
          <div className="theme-picker-options">
            <button type="button" className={`theme-option ${theme === "light" ? "selected" : ""}`} aria-pressed={theme === "light"} onClick={() => selectTheme("light")}>
              <Icon name="sun" size={14} /> Light
            </button>
            <button type="button" className={`theme-option ${theme === "black" ? "selected" : ""}`} aria-pressed={theme === "black"} onClick={() => selectTheme("black")}>
              <Icon name="moon" size={14} /> Black
            </button>
            <button type="button" className={`theme-option ${theme === "green" ? "selected" : ""}`} aria-pressed={theme === "green"} onClick={() => selectTheme("green")}>
              <span className="theme-green-dot" /> Green
            </button>
          </div>
        </div>
        <div className="workspace-label">
          <span className="workspace-avatar">
            <Icon name="flow" size={16} />
          </span>
          <div className="workspace-label-copy">
            <span className="workspace-name">Personal workspace</span>
            <small>Your investigation space</small>
          </div>
        </div>
        <p className="nav-caption">WORKSPACE</p>
        <nav aria-label="Main navigation">
          {links.map((link) => {
            const active =
              link.href === "/"
                ? path === "/"
                : path.startsWith(link.href) ||
                  (link.href === "/investigations" &&
                    path.startsWith("/investigation/"));
            return (
              <Link
                key={link.href}
                href={link.href}
                className={`nav-link ${active ? "active" : ""}`}
                aria-current={active ? "page" : undefined}
                onClick={() => setOpen(false)}
              >
                <Icon name={link.icon} />
                {link.title}
                {link.href === "/investigations" && (
                  <span className="nav-count">{data.cases.length}</span>
                )}
              </Link>
            );
          })}
        </nav>
        <div className="sidebar-bottom">
          <div className="sidebar-note">
            <span className="soft-icon">
              <Icon name="flow" />
            </span>
            <h3>Every connection counts.</h3>
            <p>Turn on-chain activity into a clearer picture.</p>
            <Link href="/guide" onClick={() => setOpen(false)}>
              Explore the workflow <Icon name="arrow" size={15} />
            </Link>
          </div>
          <Link
            className={`nav-link ${path === "/guide" ? "active" : ""}`}
            href="/guide"
            onClick={() => setOpen(false)}
          >
            <Icon name="book" /> Getting started
          </Link>
        </div>
      </aside>
      <div className="workspace-main" id="main-content">
        {storageError && (
          <div role="alert" className="storage-alert">
            {storageError}
          </div>
        )}
        {children}
        <footer className="page-footer">
          <span>
            InDexAI <span className="footer-dot">·</span> Follow the money
            on-chain.
          </span>
          <span>
            5 chains <span className="footer-dot">·</span> Early access
          </span>
        </footer>
      </div>
    </div>
  );
}
export default function WorkspaceShell({ children }: { children: ReactNode }) {
  return (
    <WorkspaceProvider>
      <Shell>{children}</Shell>
    </WorkspaceProvider>
  );
}
