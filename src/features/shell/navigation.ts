import {
  Activity,
  ArrowLeftRight,
  Boxes,
  FolderSync,
  History,
  LayoutDashboard,
  Layers,
  type LucideIcon,
  Server,
  Settings,
  SquareTerminal,
  CircleHelp,
} from "lucide-react";

export interface NavItem {
  path: string;
  key: string; // nav:<key>
  icon: LucideIcon;
  ready: boolean;
}

/** UI_UX_DESIGN §2: main sections, then settings and help at the bottom. */
export const MAIN_NAV: NavItem[] = [
  { path: "/", key: "dashboard", icon: LayoutDashboard, ready: true },
  { path: "/connections", key: "connections", icon: Server, ready: true },
  { path: "/transfer", key: "transfer", icon: FolderSync, ready: true },
  { path: "/terminal", key: "terminal", icon: SquareTerminal, ready: true },
  { path: "/monitor", key: "monitor", icon: Activity, ready: true },
  { path: "/history", key: "history", icon: History, ready: true },
  { path: "/bulk", key: "bulk", icon: Boxes, ready: true },
  { path: "/groups", key: "groups", icon: Layers, ready: true },
];

export const FOOTER_NAV: NavItem[] = [
  { path: "/settings", key: "settings", icon: Settings, ready: true },
  { path: "/help", key: "help", icon: CircleHelp, ready: true },
];

export const ICON_TRANSFERS = ArrowLeftRight;
