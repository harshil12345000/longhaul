// Name to component map for icons referenced by string (ViewDef.icon is a PascalCase Lucide name).
// Per-icon imports keep the bundle small. Add an entry here when a view needs a new icon by name.
import type { Component } from "svelte";
import Bell from "@lucide/svelte/icons/bell";
import BookOpen from "@lucide/svelte/icons/book-open";
import Circle from "@lucide/svelte/icons/circle";
import Clapperboard from "@lucide/svelte/icons/clapperboard";
import ClipboardCheck from "@lucide/svelte/icons/clipboard-check";
import Command from "@lucide/svelte/icons/command";
import Eye from "@lucide/svelte/icons/eye";
import FileText from "@lucide/svelte/icons/file-text";
import FolderOpen from "@lucide/svelte/icons/folder-open";
import FolderTree from "@lucide/svelte/icons/folder-tree";
import Gauge from "@lucide/svelte/icons/gauge";
import GitBranch from "@lucide/svelte/icons/git-branch";
import Globe from "@lucide/svelte/icons/globe";
import History from "@lucide/svelte/icons/clock-arrow-left";
import House from "@lucide/svelte/icons/house";
import Inbox from "@lucide/svelte/icons/inbox";
import Keyboard from "@lucide/svelte/icons/keyboard";
import LayoutDashboard from "@lucide/svelte/icons/layout-dashboard";
import ListChecks from "@lucide/svelte/icons/list-checks";
import MessageSquare from "@lucide/svelte/icons/message-square";
import MessagesSquare from "@lucide/svelte/icons/messages-square";
import Network from "@lucide/svelte/icons/network";
import Palette from "@lucide/svelte/icons/palette";
import Play from "@lucide/svelte/icons/play";
import Scale from "@lucide/svelte/icons/scale";
import ScrollText from "@lucide/svelte/icons/scroll-text";
import Search from "@lucide/svelte/icons/search";
import Settings from "@lucide/svelte/icons/settings";
import Sparkles from "@lucide/svelte/icons/sparkles";
import SquareTerminal from "@lucide/svelte/icons/square-terminal";
import Terminal from "@lucide/svelte/icons/terminal";
import Rocket from "@lucide/svelte/icons/rocket";
import Brain from "@lucide/svelte/icons/brain";
import Library from "@lucide/svelte/icons/library";
import Box from "@lucide/svelte/icons/box";
import CodeXml from "@lucide/svelte/icons/code-xml";
import Database from "@lucide/svelte/icons/database";
import FlaskConical from "@lucide/svelte/icons/flask-conical";
import Leaf from "@lucide/svelte/icons/leaf";
import Flame from "@lucide/svelte/icons/flame";
import Gem from "@lucide/svelte/icons/gem";
import Heart from "@lucide/svelte/icons/heart";
import Layers from "@lucide/svelte/icons/layers";
import Lightbulb from "@lucide/svelte/icons/lightbulb";
import Package from "@lucide/svelte/icons/package";
import ShoppingCart from "@lucide/svelte/icons/shopping-cart";
import Star from "@lucide/svelte/icons/star";
import WandSparkles from "@lucide/svelte/icons/wand-sparkles";
import Zap from "@lucide/svelte/icons/zap";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export const icons: Record<string, Component<any>> = {
  Bell, BookOpen, Circle, Clapperboard, ClipboardCheck, Command, Eye, FileText, FolderOpen, FolderTree, Gauge,
  GitBranch, Globe, History, House, Home: House, Inbox, Keyboard, LayoutDashboard, ListChecks, MessageSquare,
  MessagesSquare, Network, Palette, Play, Scale, ScrollText, Search, Settings, Sparkles, SquareTerminal, Terminal,
  Rocket, Brain, Library, Box, CodeXml, Database, FlaskConical, Leaf, Flame, Gem, Heart, Layers, Lightbulb, Package, ShoppingCart, Star, WandSparkles, Zap,
};

/** Glyphs offered for project icons, in picker order. */
export const PROJECT_GLYPHS = [
  "Rocket", "ShoppingCart", "CodeXml", "Database", "Package", "Layers", "Brain", "Lightbulb",
  "FlaskConical", "Leaf", "Flame", "Gem", "Heart", "Star", "Zap", "WandSparkles", "Globe", "Terminal",
];

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function iconFor(name: string): Component<any> {
  return icons[name] ?? Circle;
}
