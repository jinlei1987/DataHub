import { Table2, Eye, Shapes, KeyRound, FileJson2 } from "lucide-vue-next";

export const OBJECT_TYPES = {
  table: { label: "表", icon: Table2, title: "表数据" },
  view: { label: "视图", icon: Eye, title: "视图数据" },
  other: { label: "其他对象", icon: Shapes, title: "对象数据" },
  collection: { label: "集合", icon: FileJson2, title: "集合" },
  key: { label: "键空间", icon: KeyRound, title: "键空间" },
} as const;
export type ObjectKind = keyof typeof OBJECT_TYPES;
