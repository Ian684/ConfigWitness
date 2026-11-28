import {createRoot, type Root} from "react-dom/client";

type Page = readonly [id: string, english: string, traditionalChinese: string];

interface NavigationProps {
  pages: readonly Page[];
  language: string;
  current: string;
  onNavigate: (id: string) => void;
}

function Navigation({pages, language, current, onNavigate}: NavigationProps) {
  return pages.map(([id, english, traditionalChinese]) => (
    <button key={id} type="button" aria-current={current === id ? "page" : "false"} onClick={() => onNavigate(id)}>
      {language === "zh" ? traditionalChinese : english}
    </button>
  ));
}

let navigationRoot: Root | undefined;

export function renderNavigation(element: HTMLElement, props: NavigationProps) {
  navigationRoot ??= createRoot(element);
  navigationRoot.render(<Navigation {...props} />);
}
