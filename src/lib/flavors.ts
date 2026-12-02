import type { Driver } from "./types";

/**
 * One vendor engine that reuses another driver's wire protocol. Keep this
 * list in sync with `src-tauri/src/flavor.rs`.
 */
export interface FlavorOption {
  id: string;
  /** Prose engine name used in labels and warnings. */
  label: string;
  /** Dropdown label, including the protocol or vendor note. */
  optionLabel: string;
  driver: Driver;
  /** Port used when the connection leaves the port blank. */
  defaultPort: number;
}

export const MYSQL_FLAVORS: FlavorOption[] = [
  {
    id: "oceanbase",
    label: "OceanBase",
    optionLabel: "OceanBase（MySQL 模式）",
    driver: "mysql",
    defaultPort: 2881,
  },
  {
    id: "tidb",
    label: "TiDB",
    optionLabel: "TiDB（MySQL 兼容）",
    driver: "mysql",
    defaultPort: 4000,
  },
  {
    id: "polardbx",
    label: "PolarDB-X",
    optionLabel: "PolarDB-X（阿里云分布式）",
    driver: "mysql",
    defaultPort: 3306,
  },
  {
    id: "polardb_mysql",
    label: "PolarDB for MySQL",
    optionLabel: "PolarDB for MySQL（阿里云）",
    driver: "mysql",
    defaultPort: 3306,
  },
  {
    id: "tdsql",
    label: "TDSQL for MySQL",
    optionLabel: "TDSQL（MySQL 版）",
    driver: "mysql",
    defaultPort: 3306,
  },
  // GBase 8a 走 MySQL 协议，但服务端不支持 COM_STMT_PREPARE，sqlx 元数据
  // 查询无法执行；等文本协议路径就绪后再开放。
  {
    id: "greatsql",
    label: "GreatSQL",
    optionLabel: "GreatSQL（万里数据库）",
    driver: "mysql",
    defaultPort: 3306,
  },
  {
    id: "goldendb",
    label: "GoldenDB",
    optionLabel: "GoldenDB（中兴通讯）",
    driver: "mysql",
    defaultPort: 3306,
  },
  {
    id: "mariadb",
    label: "MariaDB",
    optionLabel: "MariaDB（MySQL 兼容）",
    driver: "mysql",
    defaultPort: 3306,
  },
];

export const POSTGRES_FLAVORS: FlavorOption[] = [
  {
    id: "kingbase",
    label: "KingbaseES",
    optionLabel: "KingbaseES（人大金仓）",
    driver: "postgres",
    defaultPort: 54321,
  },
  // openGauss 系内核排在 openGauss 前面，带品牌名的版本串优先识别自身。
  {
    id: "panweidb",
    label: "PanWeiDB",
    optionLabel: "PanWeiDB（中国移动磐维）",
    driver: "postgres",
    defaultPort: 5432,
  },
  {
    id: "gbase8c",
    label: "GBase 8c",
    optionLabel: "GBase 8c（南大通用）",
    driver: "postgres",
    defaultPort: 5432,
  },
  {
    id: "vastbase",
    label: "Vastbase",
    optionLabel: "Vastbase（海量数据）",
    driver: "postgres",
    defaultPort: 5432,
  },
  {
    id: "highgo",
    label: "HighGo",
    optionLabel: "HighGo（瀚高数据库）",
    driver: "postgres",
    defaultPort: 5866,
  },
  {
    id: "mogdb",
    label: "MogDB",
    optionLabel: "MogDB（云和恩墨）",
    driver: "postgres",
    defaultPort: 5432,
  },
  {
    id: "ivorysql",
    label: "IvorySQL",
    optionLabel: "IvorySQL",
    driver: "postgres",
    defaultPort: 5432,
  },
  {
    id: "opengauss",
    label: "openGauss",
    optionLabel: "openGauss（华为）",
    driver: "postgres",
    defaultPort: 5432,
  },
  {
    id: "gaussdb",
    label: "GaussDB",
    optionLabel: "GaussDB（华为）",
    driver: "postgres",
    defaultPort: 8000,
  },
  {
    id: "polardb_pg",
    label: "PolarDB for PostgreSQL",
    optionLabel: "PolarDB for PostgreSQL（阿里云）",
    driver: "postgres",
    defaultPort: 1921,
  },
  {
    id: "antdb",
    label: "AntDB",
    optionLabel: "AntDB（亚信科技）",
    driver: "postgres",
    defaultPort: 5432,
  },
];

export const FLAVORS: FlavorOption[] = [...MYSQL_FLAVORS, ...POSTGRES_FLAVORS];

/** Every port that belongs to a known engine; used to decide whether the
 * connection dialog may rewrite the port when the type changes. */
export const FLAVOR_PORTS: number[] = [
  3306, 5432, 6379, 27017, ...FLAVORS.map((item) => item.defaultPort),
];

export function flavorOption(id?: string | null): FlavorOption | undefined {
  return id ? FLAVORS.find((item) => item.id === id) : undefined;
}

/** Database shown when the user leaves the database blank for this engine. */
export function defaultDatabaseFor(
  driver: Driver | string,
  flavor?: string,
): string | undefined {
  if (driver !== "postgres") return undefined;
  if (flavor === "kingbase") return "test";
  if (flavor === "highgo") return "highgo";
  return undefined;
}

/** Port shown when the user leaves the port blank for this engine. */
export function defaultPortFor(
  driver: Driver | string,
  flavor?: string,
): number {
  const option = flavorOption(flavor);
  if (option && option.driver === driver) return option.defaultPort;
  if (driver === "mysql") return 3306;
  if (driver === "postgres") return 5432;
  if (driver === "redis") return 6379;
  if (driver === "mongodb") return 27017;
  return 0;
}
