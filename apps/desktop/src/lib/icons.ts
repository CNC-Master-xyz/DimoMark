/**
 * The icons of the app (M3 decision 26): Lucide, ISC license, pinned in package.json. Each icon
 * is imported from its own file so only these ship. Add new icons here, never import Lucide
 * elsewhere, so the list of shipped icons stays in one place.
 */

import type { LucideProps } from "@lucide/svelte";
import type { Component } from "svelte";

import ArrowLeft from "@lucide/svelte/icons/arrow-left";
import BadgeInfo from "@lucide/svelte/icons/badge-info";
import Ban from "@lucide/svelte/icons/ban";
import BadgeCheck from "@lucide/svelte/icons/badge-check";
import Check from "@lucide/svelte/icons/check";
import CheckCheck from "@lucide/svelte/icons/check-check";
import ChevronUp from "@lucide/svelte/icons/chevron-up";
import CircleCheck from "@lucide/svelte/icons/circle-check";
import EyeOff from "@lucide/svelte/icons/eye-off";
import ListX from "@lucide/svelte/icons/list-x";
import SquarePen from "@lucide/svelte/icons/square-pen";
import TextSearch from "@lucide/svelte/icons/text-search";
import ChevronDown from "@lucide/svelte/icons/chevron-down";
import ChevronLeft from "@lucide/svelte/icons/chevron-left";
import CircleDot from "@lucide/svelte/icons/circle-dot";
import Copy from "@lucide/svelte/icons/copy";
import Crop from "@lucide/svelte/icons/crop";
import FileDiff from "@lucide/svelte/icons/file-diff";
import FileX from "@lucide/svelte/icons/file-x";
import Printer from "@lucide/svelte/icons/printer";
import X from "@lucide/svelte/icons/x";
import ArrowRight from "@lucide/svelte/icons/arrow-right";
import CircleDashed from "@lucide/svelte/icons/circle-dashed";
import CircleHelp from "@lucide/svelte/icons/circle-help";
import CirclePlus from "@lucide/svelte/icons/circle-plus";
import CircleX from "@lucide/svelte/icons/circle-x";
import ClipboardList from "@lucide/svelte/icons/clipboard-list";
import ClipboardPaste from "@lucide/svelte/icons/clipboard-paste";
import FileInput from "@lucide/svelte/icons/file-input";
import Eraser from "@lucide/svelte/icons/eraser";
import ExternalLink from "@lucide/svelte/icons/external-link";
import Eye from "@lucide/svelte/icons/eye";
import FileCheck from "@lucide/svelte/icons/file-check";
import FileOutput from "@lucide/svelte/icons/file-output";
import FileText from "@lucide/svelte/icons/file-text";
import FilePlus from "@lucide/svelte/icons/file-plus";
import FolderCheck from "@lucide/svelte/icons/folder-check";
import FolderOpen from "@lucide/svelte/icons/folder-open";
import GitCompare from "@lucide/svelte/icons/git-compare";
import Grid3x3 from "@lucide/svelte/icons/grid-3x3";
import Hash from "@lucide/svelte/icons/hash";
import IdCard from "@lucide/svelte/icons/id-card";
import Info from "@lucide/svelte/icons/info";
import ListChecks from "@lucide/svelte/icons/list-checks";
import ListOrdered from "@lucide/svelte/icons/list-ordered";
import ArrowUpRight from "@lucide/svelte/icons/arrow-up-right";
import Maximize from "@lucide/svelte/icons/maximize";
import Moon from "@lucide/svelte/icons/moon";
import MousePointer2 from "@lucide/svelte/icons/mouse-pointer-2";
import MousePointerClick from "@lucide/svelte/icons/mouse-pointer-click";
import Palette from "@lucide/svelte/icons/palette";
import PanelBottom from "@lucide/svelte/icons/panel-bottom";
import PanelRight from "@lucide/svelte/icons/panel-right";
import Pencil from "@lucide/svelte/icons/pencil";
import PencilRuler from "@lucide/svelte/icons/pencil-ruler";
import Plus from "@lucide/svelte/icons/plus";
import Redo2 from "@lucide/svelte/icons/redo-2";
import RefreshCw from "@lucide/svelte/icons/refresh-cw";
import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
import RotateCw from "@lucide/svelte/icons/rotate-cw";
import Ruler from "@lucide/svelte/icons/ruler";
import Save from "@lucide/svelte/icons/save";
import SaveAll from "@lucide/svelte/icons/save-all";
import ScanSearch from "@lucide/svelte/icons/scan-search";
import ScanText from "@lucide/svelte/icons/scan-text";
import Settings from "@lucide/svelte/icons/settings";
import Signpost from "@lucide/svelte/icons/signpost";
import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
import SquareDashed from "@lucide/svelte/icons/square-dashed";
import Stamp from "@lucide/svelte/icons/stamp";
import Sun from "@lucide/svelte/icons/sun";
import Table2 from "@lucide/svelte/icons/table-2";
import Trash2 from "@lucide/svelte/icons/trash-2";
import Undo2 from "@lucide/svelte/icons/undo-2";
import ZoomIn from "@lucide/svelte/icons/zoom-in";
import ZoomOut from "@lucide/svelte/icons/zoom-out";
import PackageCheck from "@lucide/svelte/icons/package-check";

export type Icon = Component<LucideProps>;

export const icons = {
  about: BadgeInfo,
  adjustImage: Crop,
  addParts: Plus,
  back: ChevronLeft,
  close: X,
  closeProject: FileX,
  copy: Copy,
  projectBalloonStyle: CircleDot,
  print: Printer,
  recentFile: FileText,
  remove: X,
  balloonStyle: Palette,
  checkSheet: ClipboardList,
  clearCell: Eraser,
  companyTables: Table2,
  compareRevisions: GitCompare,
  decimalRules: Hash,
  delete: Trash2,
  drawView: SquareDashed,
  editValue: Pencil,
  fit: Maximize,
  guide: Signpost,
  help: CircleHelp,
  inspectionReport: FileCheck,
  issueReport: Stamp,
  measure: Ruler,
  moveLeft: ArrowLeft,
  moveRight: ArrowRight,
  newProject: FilePlus,
  newRevision: FileDiff,
  numberingOptions: SlidersHorizontal,
  onlyFailed: CircleX,
  onlyMissing: CircleDashed,
  openAfter: ExternalLink,
  openDemo: PencilRuler,
  openSample: FolderCheck,
  openProject: FolderOpen,
  importResults: FileInput,
  paste: ClipboardPaste,
  place: CirclePlus,
  previewNumbers: Eye,
  profile: IdCard,
  projectInfo: Info,
  redo: Redo2,
  report: FileText,
  review: ScanSearch,
  reviewAccept: CircleCheck,
  reviewAcceptAbove: CheckCheck,
  reviewCoverage: TextSearch,
  reviewDiscardRejected: ListX,
  reviewEdit: SquarePen,
  reviewIgnore: EyeOff,
  reviewNext: ChevronDown,
  reviewPrevious: ChevronUp,
  reviewReject: Ban,
  reviewVerify: BadgeCheck,
  renumber: ListOrdered,
  rotateLeft: RotateCcw,
  rotateRight: RotateCw,
  save: Save,
  saveAs: SaveAll,
  saveCopy: FileOutput,
  select: MousePointer2,
  options: Settings,
  selectHint: MousePointerClick,
  setupChecklist: ListChecks,
  sidePanel: PanelRight,
  stepDone: Check,
  table: PanelBottom,
  themeDark: Moon,
  themeLight: Sun,
  undo: Undo2,
  unfold: ChevronDown,
  updateLimits: RefreshCw,
  zoneGrid: Grid3x3,
  zoomIn: ZoomIn,
  zoomOut: ZoomOut,
  placeAgain: ArrowUpRight,
  firstArticle: BadgeCheck,
  initialSample: PackageCheck,
  detect: ScanText,
} satisfies Record<string, Icon>;
