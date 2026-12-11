<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from "vue";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import DriverIcon from "./DriverIcon.vue";
import Icon from "./Icon.vue";
import * as api from "../lib/api";
import {
  FLAVOR_PORTS,
  MYSQL_FLAVORS,
  POSTGRES_FLAVORS,
  defaultDatabaseFor,
  defaultPortFor,
  flavorOption,
} from "../lib/flavors";
import type {
  ConnectionConfig,
  ConnectionEnvironment,
  Driver,
  SshAuth,
  SslMode,
} from "../lib/types";

const props = defineProps<{
  open: boolean;
  editing: ConnectionConfig | null;
  saveError?: string | null;
  defaultGroup?: string;
}>();

const emit = defineEmits<{
  close: [];
  save: [
    payload: {
      config: ConnectionConfig;
      password?: string;
      mongoUriSecret?: string;
      sshPassword?: string;
      sshKeyPassphrase?: string;
    },
  ];
}>();

const palette = ["#58a6ff", "#3fb950", "#d29922", "#f85149", "#bc8cff", "#39c5cf"];

type ConnectionType = string;

const form = reactive<{
  id: string;
  name: string;
  driver: Driver;
  flavor: string;
  group: string;
  color: string;
  file: string;
  host: string;
  port: number;
  username: string;
  password: string;
  database: string;
  mongoAuthSource: string;
  mongoUriMode: boolean;
  mongoUri: string;
  redisMode: "standalone" | "cluster" | "sentinel";
  redisNodes: string;
  redisSentinelMaster: string;
  sslMode: SslMode;
  sslCaPath: string;
  sslClientCertPath: string;
  sslClientKeyPath: string;
  savePassword: boolean;
  sshEnabled: boolean;
  sshHost: string;
  sshPort: number;
  sshUsername: string;
  sshAuth: SshAuth;
  sshKeyPath: string;
  sshKeyPassphrase: string;
  saveSshKeyPassphrase: boolean;
  sshPassword: string;
  saveSshPassword: boolean;
  readOnly: boolean;
  environment: ConnectionEnvironment;
}>({
  id: "",
  name: "",
  driver: "mysql",
  flavor: "",
  group: "",
  color: palette[0],
  file: "",
  host: "127.0.0.1",
  port: 3306,
  username: "root",
  password: "",
  database: "",
  mongoAuthSource: "admin",
  mongoUriMode: false,
  mongoUri: "",
  redisMode: "standalone",
  redisNodes: "",
  redisSentinelMaster: "",
  sslMode: "disabled",
  sslCaPath: "",
  sslClientCertPath: "",
  sslClientKeyPath: "",
  savePassword: true,
  sshEnabled: false,
  sshHost: "",
  sshPort: 22,
  sshUsername: "",
  sshAuth: "key",
  sshKeyPath: "",
  sshKeyPassphrase: "",
  saveSshKeyPassphrase: true,
  sshPassword: "",
  saveSshPassword: true,
  readOnly: false,
  environment: "",
});

// Protocol-compatible vendors (OceanBase, TiDB, KingbaseES, …) are offered as
// their own connection types but reuse the MySQL / PostgreSQL driver; `flavor`
// only changes the label, icon, port default and compatibility guards.
const connectionType = computed<ConnectionType>({
  get: () => form.flavor || form.driver,
  set: (value) => {
    const option = flavorOption(value);
    form.driver = option?.driver ?? (value as Driver);
    form.flavor = option?.id ?? "";
  },
});

// Native <option> cannot render images, so the type picker is a custom
// listbox that shows each vendor's icon.
interface TypeChoice {
  id: string;
  label: string;
  driver: Driver;
  flavor: string;
}

const BASE_TYPE_CHOICES: TypeChoice[] = [
  { id: "mysql", label: "MySQL", driver: "mysql", flavor: "" },
  { id: "postgres", label: "PostgreSQL", driver: "postgres", flavor: "" },
  { id: "mongodb", label: "MongoDB", driver: "mongodb", flavor: "" },
  { id: "redis", label: "Redis", driver: "redis", flavor: "" },
  { id: "sqlite", label: "SQLite", driver: "sqlite", flavor: "" },
];

const typeGroups = computed(() => [
  { label: "基础类型", items: BASE_TYPE_CHOICES },
  {
    label: "MySQL 协议兼容",
    items: MYSQL_FLAVORS.map((item) => ({
      id: item.id,
      label: item.optionLabel,
      driver: item.driver,
      flavor: item.id,
    })),
  },
  {
    label: "PostgreSQL 协议兼容",
    items: POSTGRES_FLAVORS.map((item) => ({
      id: item.id,
      label: item.optionLabel,
      driver: item.driver,
      flavor: item.id,
    })),
  },
]);

const typeChoices = computed(() =>
  typeGroups.value.flatMap((group) => group.items),
);
const connectionTypeLabel = computed(
  () =>
    typeChoices.value.find((item) => item.id === connectionType.value)
      ?.label ?? connectionType.value,
);

const typeMenuOpen = ref(false);
const typeActiveId = ref("");
const typeMenuStyle = ref<Record<string, string>>({});
const typePicker = ref<HTMLElement | null>(null);
const typeTrigger = ref<HTMLButtonElement | null>(null);
const typeMenu = ref<HTMLElement | null>(null);

function openTypeMenu() {
  if (typeMenuOpen.value) return;
  typeActiveId.value = connectionType.value;
  typeMenuOpen.value = true;
  attachTypeMenuListeners();
  void nextTick(() => {
    positionTypeMenu();
    typeMenu.value?.focus();
    scrollTypeActiveIntoView();
  });
}

function closeTypeMenu(refocus: boolean) {
  if (!typeMenuOpen.value) return;
  typeMenuOpen.value = false;
  typeActiveId.value = "";
  detachTypeMenuListeners();
  if (refocus) void nextTick(() => typeTrigger.value?.focus());
}

function toggleTypeMenu() {
  if (typeMenuOpen.value) {
    closeTypeMenu(false);
  } else {
    openTypeMenu();
  }
}

function selectType(id: string) {
  if (!id) return;
  connectionType.value = id;
  closeTypeMenu(true);
}

function positionTypeMenu() {
  const trigger = typeTrigger.value;
  if (!trigger) return;
  const rect = trigger.getBoundingClientRect();
  const width = Math.min(
    Math.max(rect.width, 320),
    Math.max(240, window.innerWidth - 16),
  );
  const left = Math.min(
    Math.max(8, rect.left),
    Math.max(8, window.innerWidth - width - 8),
  );
  const style: Record<string, string> = {
    left: `${left}px`,
    width: `${width}px`,
  };
  const spaceBelow = window.innerHeight - rect.bottom - 8;
  const spaceAbove = rect.top - 8;
  if (spaceBelow >= 300 || spaceBelow >= spaceAbove) {
    style.top = `${rect.bottom + 4}px`;
    style.maxHeight = `${Math.min(420, Math.max(160, spaceBelow))}px`;
  } else {
    style.bottom = `${window.innerHeight - rect.top + 4}px`;
    style.maxHeight = `${Math.min(420, Math.max(160, spaceAbove))}px`;
  }
  typeMenuStyle.value = style;
}

function scrollTypeActiveIntoView() {
  void nextTick(() => {
    typeMenu.value
      ?.querySelector<HTMLElement>(".type-menu-item.active")
      ?.scrollIntoView({ block: "nearest" });
  });
}

function onTypeMenuKeydown(event: KeyboardEvent) {
  const items = typeChoices.value;
  if (!items.length) return;
  const index = items.findIndex((item) => item.id === typeActiveId.value);
  const moveTo = (next: number) => {
    const normalized = (next + items.length) % items.length;
    typeActiveId.value = items[normalized].id;
    scrollTypeActiveIntoView();
  };
  if (event.key === "ArrowDown") {
    event.preventDefault();
    moveTo(index < 0 ? 0 : index + 1);
  } else if (event.key === "ArrowUp") {
    event.preventDefault();
    moveTo(index < 0 ? items.length - 1 : index - 1);
  } else if (event.key === "Home") {
    event.preventDefault();
    moveTo(0);
  } else if (event.key === "End") {
    event.preventDefault();
    moveTo(items.length - 1);
  } else if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    selectType(typeActiveId.value);
  } else if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    closeTypeMenu(true);
  } else if (event.key === "Tab") {
    closeTypeMenu(false);
  }
}

function onTypeDocumentPointerDown(event: PointerEvent) {
  const target = event.target as Node | null;
  if (!target) return;
  if (typePicker.value?.contains(target) || typeMenu.value?.contains(target)) {
    return;
  }
  closeTypeMenu(false);
}

function onTypeWindowResize() {
  if (typeMenuOpen.value) positionTypeMenu();
}

function onTypeDocumentScroll(event: Event) {
  const target = event.target;
  if (target instanceof Node && typeMenu.value?.contains(target)) return;
  closeTypeMenu(false);
}

let typeMenuListeners = false;

function attachTypeMenuListeners() {
  if (typeMenuListeners) return;
  typeMenuListeners = true;
  document.addEventListener("pointerdown", onTypeDocumentPointerDown, true);
  document.addEventListener("scroll", onTypeDocumentScroll, true);
  window.addEventListener("resize", onTypeWindowResize);
}

function detachTypeMenuListeners() {
  if (!typeMenuListeners) return;
  typeMenuListeners = false;
  document.removeEventListener("pointerdown", onTypeDocumentPointerDown, true);
  document.removeEventListener("scroll", onTypeDocumentScroll, true);
  window.removeEventListener("resize", onTypeWindowResize);
}

// Skip default-port rewrites while populating the form from an existing
// connection, so custom ports survive editing.
let populatingForm = false;

const testing = ref(false);
const testMessage = ref("");
const error = ref("");
const keyPassphraseSaved = ref(false);
const mongoUriSecretSaved = ref(false);
const mongoUriDirty = ref(false);
const modeSnapshot = ref("");

const passwordPlaceholder = computed(() => {
  if (props.editing?.hasPassword) return "已保存，留空保持不变";
  if (form.driver === "redis") return "Redis 密码（可选）";
  if (form.driver === "mongodb") return "MongoDB 密码（可选）";
  return "数据库密码";
});

const mongoUriPlaceholder = computed(() => {
  if (mongoUriSecretSaved.value && !mongoUriDirty.value) {
    return "已保存连接串，留空保持不变";
  }
  return "mongodb://user:password@127.0.0.1:27017/mydb?authSource=admin";
});

const sshPasswordPlaceholder = computed(() =>
  props.editing?.hasSshPassword ? "已保存，留空保持不变" : "SSH 密码",
);

const sshKeyPassphrasePlaceholder = computed(() =>
  keyPassphraseSaved.value
    ? "已保存，留空保持不变"
    : "私钥口令（可选）",
);

const devLocalCredentials =
  import.meta.env.DEV &&
  navigator.platform.toUpperCase().includes("MAC");
const passwordStorageLabel = computed(() =>
  devLocalCredentials
    ? "保存密码到本机凭据文件（开发版，仅当前用户可读）"
    : "保存密码到系统钥匙串",
);
const mongoUriStorageLabel = computed(() =>
  devLocalCredentials
    ? "保存连接串到本机凭据文件（开发版，仅当前用户可读）"
    : "保存连接串到系统钥匙串",
);
const sshPasswordStorageLabel = computed(() =>
  devLocalCredentials
    ? "保存 SSH 密码到本机凭据文件（开发版）"
    : "保存 SSH 密码到系统钥匙串",
);
const keyPassphraseStorageLabel = computed(() =>
  devLocalCredentials
    ? "保存私钥口令到本机凭据文件（开发版）"
    : "保存私钥口令到系统钥匙串",
);

watch(
  [() => props.open, () => props.editing],
  ([open, editing]) => {
    if (!open) return;
    error.value = "";
    testMessage.value = "";
    populatingForm = true;

    if (editing) {
      form.id = editing.id;
      form.name = editing.name;
      form.driver = editing.driver;
      form.flavor = editing.flavor ?? "";
      form.group = editing.group;
      form.color = editing.color || palette[0];
      form.file = editing.file;
      form.host = editing.host || "127.0.0.1";
      form.port = editing.port || defaultPortFor(editing.driver, editing.flavor);
      form.username = editing.username;
      form.password = "";
      form.database = editing.database;
      form.mongoAuthSource = editing.mongoAuthSource || "admin";
      form.mongoUriMode = editing.mongoUriMode ?? false;
      form.mongoUri = editing.mongoUri ?? "";
      form.redisMode =
        editing.redisMode === "cluster" || editing.redisMode === "sentinel"
          ? editing.redisMode
          : "standalone";
      form.redisNodes = editing.redisNodes ?? "";
      form.redisSentinelMaster = editing.redisSentinelMaster ?? "";
      form.sslMode = editing.sslMode;
      form.sslCaPath = editing.sslCaPath ?? "";
      form.sslClientCertPath = editing.sslClientCertPath ?? "";
      form.sslClientKeyPath = editing.sslClientKeyPath ?? "";
      form.savePassword = editing.savePassword;
      form.sshEnabled = editing.sshEnabled;
      form.sshHost = editing.sshHost;
      form.sshPort = editing.sshPort || 22;
      form.sshUsername = editing.sshUsername;
      form.sshAuth = editing.sshAuth;
      form.sshKeyPath = editing.sshKeyPath;
      form.sshKeyPassphrase = "";
      form.saveSshKeyPassphrase = editing.saveSshKeyPassphrase;
      keyPassphraseSaved.value = editing.hasSshKeyPassphrase;
      form.sshPassword = "";
      form.saveSshPassword = editing.saveSshPassword;
      form.readOnly = editing.readOnly;
      form.environment = editing.environment ?? "";
      mongoUriSecretSaved.value = Boolean(
        editing.hasMongoUriSecret ||
          (editing.savePassword && editing.mongoUri?.includes("******")),
      );
      mongoUriDirty.value = false;
      if (form.mongoUriMode) form.sshEnabled = false;
      if (form.driver === "redis" && form.redisMode !== "standalone") {
        form.sshEnabled = false;
      }
    } else {
      form.id = "";
      form.name = "";
      form.driver = "mysql";
      form.flavor = "";
      form.group = props.defaultGroup ?? "";
      form.color = palette[0];
      form.file = "";
      form.host = "127.0.0.1";
      form.port = 3306;
      form.username = "root";
      form.password = "";
      form.database = "";
      form.mongoAuthSource = "admin";
      form.mongoUriMode = false;
      form.mongoUri = "";
      form.redisMode = "standalone";
      form.redisNodes = "";
      form.redisSentinelMaster = "";
      // Encrypt remote MySQL / PostgreSQL connections when the server
      // supports TLS; fall back automatically when it does not. Redis and
      // MongoDB TLS stays opt-in because their UI only offers strict modes.
      form.sslMode = "preferred";
      form.sslCaPath = "";
      form.sslClientCertPath = "";
      form.sslClientKeyPath = "";
      form.savePassword = true;
      form.sshEnabled = false;
      form.sshHost = "";
      form.sshPort = 22;
      form.sshUsername = "";
      form.sshAuth = "key";
      form.sshKeyPath = "";
      form.sshKeyPassphrase = "";
      form.saveSshKeyPassphrase = true;
      keyPassphraseSaved.value = false;
      form.sshPassword = "";
      form.saveSshPassword = true;
      form.readOnly = false;
      form.environment = "";
      mongoUriSecretSaved.value = false;
      mongoUriDirty.value = false;
    }
    modeSnapshot.value = modeFieldsSnapshot();
    void nextTick(() => {
      populatingForm = false;
    });
  },
  { immediate: true },
);

function defaultSslModeFor(type: string): SslMode {
  return type === "redis" || type === "mongodb" || type === "sqlite"
    ? "disabled"
    : "preferred";
}

watch(
  () => connectionType.value,
  (type, previous) => {
    if (!populatingForm) {
      if (!form.id && form.sslMode === defaultSslModeFor(previous)) {
        form.sslMode = defaultSslModeFor(type);
      } else if (form.sslMode === "preferred" && defaultSslModeFor(type) === "disabled") {
        form.sslMode = "disabled";
      }
      if (!form.port || FLAVOR_PORTS.includes(form.port)) {
        form.port = defaultPortFor(form.driver, form.flavor);
      }
      if (type === "redis" && !form.database.trim()) form.database = "0";
      if (type === "mongodb" && !form.mongoAuthSource.trim()) {
        form.mongoAuthSource = "admin";
      }
    }
    // Changing the database type resets the form defaults; do not treat those
    // automatic changes as unsaved user input for the connection-method prompt.
    modeSnapshot.value = modeFieldsSnapshot();
  },
);

watch(
  () => props.saveError,
  (value) => {
    if (value) error.value = value;
  },
);

watch(
  form,
  () => {
    testMessage.value = "";
  },
  { deep: true },
);

function modeFieldsSnapshot(): string {
  return JSON.stringify({
    host: form.host,
    port: form.port,
    username: form.username,
    password: form.password,
    database: form.database,
    mongoAuthSource: form.mongoAuthSource,
    sslMode: form.sslMode,
    mongoUri: form.mongoUri,
    redisMode: form.redisMode,
    redisNodes: form.redisNodes,
    redisSentinelMaster: form.redisSentinelMaster,
  });
}

function setMongoUriMode(next: boolean) {
  if (form.mongoUriMode === next) return;
  if (
    modeSnapshot.value &&
    modeFieldsSnapshot() !== modeSnapshot.value &&
    !window.confirm("切换连接方式会清空当前方式的未保存输入。继续切换？")
  ) {
    return;
  }
  form.mongoUriMode = next;
  testMessage.value = "";
  if (next) {
    form.sshEnabled = false;
  } else if (!form.mongoUri.trim() && props.editing?.mongoUri) {
    form.mongoUri = props.editing.mongoUri;
  }
  modeSnapshot.value = modeFieldsSnapshot();
}

function setRedisMode(next: "standalone" | "cluster" | "sentinel") {
  if (form.redisMode === next) return;
  if (
    modeSnapshot.value &&
    modeFieldsSnapshot() !== modeSnapshot.value &&
    !window.confirm("切换 Redis 拓扑会清空当前方式的未保存输入。继续切换？")
  ) {
    return;
  }
  form.redisMode = next;
  testMessage.value = "";
  if (next === "standalone") {
    form.redisNodes = "";
    form.redisSentinelMaster = "";
  } else {
    // Cluster / Sentinel take a seed list; seed it from the host / port that
    // is already filled in so users do not retype the first node.
    if (!form.redisNodes.trim() && form.host.trim()) {
      form.redisNodes = `${form.host.trim()}:${Number(form.port) || 6379}`;
    }
    form.sshEnabled = false;
    if (next === "cluster") form.database = "0";
  }
  modeSnapshot.value = modeFieldsSnapshot();
}

function redisNodesIssue(): string | null {
  const raw = form.redisNodes.trim();
  if (!raw) return "请至少填写一个节点（host:port，每行一个）";
  for (const line of raw.split(/[\s,;]+/)) {
    const node = line.trim();
    if (!node) continue;
    const address = node.replace(/^rediss?:\/\//i, "").replace(/\/.*$/, "");
    const hostPart = address.includes("@")
      ? address.slice(address.lastIndexOf("@") + 1)
      : address;
    const match = /^\[([^\]]+)\]:(\d+)$/.exec(hostPart) ??
      /^([^:]+):(\d+)$/.exec(hostPart);
    if (!match) return `节点格式应为 host:port：${node}`;
    const port = Number(match[2]);
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      return `节点端口无效：${node}`;
    }
  }
  return null;
}

function uriHasSecret(uri: string): boolean {
  const rest = uri.includes("://") ? uri.split("://")[1] ?? "" : uri;
  const authority = rest.split(/[/?#]/)[0] ?? "";
  const at = authority.lastIndexOf("@");
  if (at >= 0 && authority.slice(0, at).includes(":")) return true;
  const query = rest.split("?")[1]?.split("#")[0] ?? "";
  return query.split("&").some((pair) => {
    const [key, value] = pair.split("=");
    if (!value) return false;
    return ["password", "secret", "token", "key"].some((needle) =>
      (key ?? "").toLowerCase().includes(needle),
    );
  });
}

function currentMongoUriSecret(): string | undefined {
  if (form.driver !== "mongodb" || !form.mongoUriMode) return undefined;
  const value = form.mongoUri.trim();
  if (!value || value.includes("******")) return undefined;
  if (!mongoUriDirty.value && !form.id) return value;
  if (!mongoUriDirty.value) return undefined;
  return value;
}

async function clearMongoUriSecret() {
  const id = props.editing?.id;
  if (!id) return;
  if (
    !window.confirm(
      "清除已保存的连接串密码后，连接需要重新输入完整连接串。继续？",
    )
  ) {
    return;
  }
  try {
    await api.clearConnectionSecret(id, "mongo-uri");
    mongoUriSecretSaved.value = false;
    mongoUriDirty.value = false;
    form.savePassword = false;
    testMessage.value = "已清除保存的连接串";
  } catch (reason) {
    error.value = String(reason);
  }
}

function onKeydown(event: KeyboardEvent) {
  if (!props.open || event.key !== "Escape") return;
  // Escape closes the type picker first; only the next Escape closes the dialog.
  if (typeMenuOpen.value) {
    closeTypeMenu(true);
    return;
  }
  emit("close");
}

watch(
  () => props.open,
  (open) => {
    if (open) {
      document.addEventListener("keydown", onKeydown);
    } else {
      document.removeEventListener("keydown", onKeydown);
      closeTypeMenu(false);
    }
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKeydown);
  detachTypeMenuListeners();
});

function toConfig(): ConnectionConfig {
  const redis = form.driver === "redis";
  const redisStandalone = !redis || form.redisMode === "standalone";
  const sshEnabled =
    (form.driver === "mongodb" && form.mongoUriMode) ||
    (redis && !redisStandalone)
      ? false
      : form.sshEnabled;
  return {
    id: form.id,
    name: form.name.trim(),
    driver: form.driver,
    flavor: form.flavor || undefined,
    group: form.group.trim(),
    color: form.color,
    file: form.file.trim(),
    host: form.host.trim(),
    port: Number(form.port) || defaultPortFor(form.driver, form.flavor),
    username: form.username.trim(),
    database: form.database.trim(),
    mongoAuthSource: form.mongoAuthSource.trim(),
    mongoUriMode: form.driver === "mongodb" && form.mongoUriMode,
    mongoUri: form.driver === "mongodb" ? form.mongoUri.trim() : "",
    redisMode: redis ? form.redisMode : undefined,
    redisNodes:
      redis && !redisStandalone
        ? form.redisNodes
            .split(/[\s,;]+/)
            .map((node) => node.trim())
            .filter(Boolean)
            .join("\n")
        : "",
    redisSentinelMaster:
      redis && form.redisMode === "sentinel"
        ? form.redisSentinelMaster.trim()
        : "",
    sslMode: form.sslMode,
    sslCaPath: form.sslCaPath.trim(),
    sslClientCertPath: form.sslClientCertPath.trim(),
    sslClientKeyPath: form.sslClientKeyPath.trim(),
    sshEnabled,
    sshHost: form.sshHost.trim(),
    sshPort: Number(form.sshPort) || 22,
    sshUsername: form.sshUsername.trim(),
    sshAuth: form.sshAuth,
    sshKeyPath: form.sshKeyPath.trim(),
    savePassword: form.driver === "sqlite" ? false : form.savePassword,
    saveSshPassword:
      sshEnabled && form.sshAuth === "password" ? form.saveSshPassword : false,
    saveSshKeyPassphrase:
      sshEnabled && form.sshAuth === "key"
        ? form.saveSshKeyPassphrase
        : false,
    readOnly: form.readOnly,
    environment: form.environment,
    hasPassword: props.editing?.hasPassword ?? false,
    hasMongoUriSecret: mongoUriSecretSaved.value,
    hasSshPassword: props.editing?.hasSshPassword ?? false,
    hasSshKeyPassphrase: keyPassphraseSaved.value,
  };
}

async function browse() {
  error.value = "";
  const selected = await openDialog({
    multiple: false,
    directory: false,
    filters: [{ name: "SQLite 数据库", extensions: ["db", "sqlite", "sqlite3"] }],
  });

  if (typeof selected !== "string") return;

  form.file = selected;
  if (!form.name) {
    const filename = selected.replace(/\\/g, "/").split("/").pop() ?? "";
    form.name = filename.replace(/\.(db|sqlite|sqlite3)$/i, "");
  }
}

async function browseKey() {
  error.value = "";
  const selected = await openDialog({
    multiple: false,
    directory: false,
    title: "选择 SSH 私钥",
  });

  if (typeof selected === "string") {
    form.sshKeyPath = selected;
  }
}

async function browseTlsFile(
  kind: "ca" | "cert" | "key",
) {
  error.value = "";
  const selected = await openDialog({
    multiple: false,
    directory: false,
    title:
      kind === "ca"
        ? "选择 CA 证书"
        : kind === "cert"
          ? "选择客户端证书"
          : "选择客户端私钥",
    filters: [
      { name: "证书 / 私钥", extensions: ["pem", "crt", "cer", "key"] },
    ],
  });
  if (typeof selected !== "string") return;
  if (kind === "ca") form.sslCaPath = selected;
  else if (kind === "cert") form.sslClientCertPath = selected;
  else form.sslClientKeyPath = selected;
}

function validate(): boolean {
  if (!form.name.trim()) {
    error.value = "请输入连接名称";
    return false;
  }
  if (form.driver === "sqlite" && !form.file.trim()) {
    error.value = "请选择 SQLite 文件";
    return false;
  }
  if (form.driver === "redis") {
    if (form.redisMode === "standalone") {
      if (!form.host.trim()) {
        error.value = "请输入主机地址";
        return false;
      }
    } else {
      const issue = redisNodesIssue();
      if (issue) {
        error.value = issue;
        return false;
      }
      if (form.redisMode === "sentinel" && !form.redisSentinelMaster.trim()) {
        error.value = "Sentinel 模式需要填写 Master 名称";
        return false;
      }
    }
    const database = form.database.trim();
    if (database && !/^\d+$/.test(database)) {
      error.value = "Redis 数据库编号必须是非负整数";
      return false;
    }
    if (form.redisMode === "cluster" && database && database !== "0") {
      error.value = "Redis Cluster 只支持数据库 0";
      return false;
    }
  }
  if (form.driver === "mysql" || form.driver === "postgres") {
    if (!form.host.trim()) {
      error.value = "请输入主机地址";
      return false;
    }
    if (!form.username.trim()) {
      error.value = "请输入用户名";
      return false;
    }
  }
  if (form.driver === "mongodb" && form.mongoUriMode) {
    const uri = form.mongoUri.trim();
    if (!uri && !(mongoUriSecretSaved.value && props.editing)) {
      error.value = "请输入 MongoDB 连接串";
      return false;
    }
    if (uri.length > 2048) {
      error.value = "连接串不能超过 2048 个字符";
      return false;
    }
    const lower = uri.toLowerCase();
    if (mongoUriDirty.value && uri.includes("******")) {
      error.value =
        "修改连接串时请重新输入完整连接串（含密码）；也可以先清除已保存连接串";
      return false;
    }
    if (
      uri &&
      !lower.startsWith("mongodb://") &&
      !lower.startsWith("mongodb+srv://")
    ) {
      error.value =
        "连接串只支持 mongodb:// 或 mongodb+srv://，例如 mongodb://user:password@127.0.0.1:27017/mydb?authSource=admin";
      return false;
    }
    if (
      lower.startsWith("mongodb+srv://") &&
      lower.replace(/\s/g, "").includes("directconnection=true")
    ) {
      error.value = "mongodb+srv 与 directConnection=true 不兼容，请移除该参数";
      return false;
    }
  } else if (form.driver === "mongodb" && !form.host.trim()) {
    error.value = "请输入主机地址";
    return false;
  }
  if (form.sshEnabled && form.driver !== "sqlite") {
    if (!form.sshHost.trim()) {
      error.value = "请输入 SSH 主机";
      return false;
    }
    if (!form.sshUsername.trim()) {
      error.value = "请输入 SSH 用户名";
      return false;
    }
    if (form.sshAuth === "key" && !form.sshKeyPath.trim()) {
      error.value = "请选择 SSH 私钥";
      return false;
    }
  }
  return true;
}

async function test() {
  error.value = "";
  testMessage.value = "";
  if (!validate()) return;

  testing.value = true;
  try {
    const info = await api.testConnection(
      toConfig(),
      form.password || undefined,
      currentMongoUriSecret(),
      form.sshPassword || undefined,
      form.sshKeyPassphrase || undefined,
    );
    const detected = flavorOption(info.flavor);
    if (detected) {
      const switched = connectionType.value !== detected.id;
      if (switched) {
        // Keep the port that was just verified; the type watcher would
        // otherwise rewrite known ports to the detected engine's default.
        populatingForm = true;
        connectionType.value = detected.id;
        void nextTick(() => {
          populatingForm = false;
        });
      }
      testMessage.value = `连接成功 · 检测到 ${detected.label}${
        info.version ? `（${info.version}）` : ""
      }${switched ? `，已切换为 ${detected.label} 类型` : ""}`;
    } else {
      testMessage.value =
        form.driver === "mongodb" && form.mongoUriMode
          ? "连接成功 · TLS / SRV 由连接串控制"
          : "连接成功";
    }
  } catch (reason) {
    error.value = String(reason);
  } finally {
    testing.value = false;
  }
}

async function clearKeyPassphrase() {
  const id = props.editing?.id;
  if (!id) return;
  try {
    await api.clearConnectionSecret(id, "ssh-key");
    form.sshKeyPassphrase = "";
    form.saveSshKeyPassphrase = false;
    keyPassphraseSaved.value = false;
    testMessage.value = "已清除保存的私钥口令";
  } catch (reason) {
    error.value = String(reason);
  }
}

function submit() {
  error.value = "";
  if (!validate()) return;
  const uriSecret = currentMongoUriSecret();
  if (
    form.driver === "mongodb" &&
    form.mongoUriMode &&
    uriSecret &&
    mongoUriSecretSaved.value &&
    !uriHasSecret(uriSecret) &&
    !window.confirm(
      "新连接串没有密码，继续将清除已保存的连接串密码。确定保存？",
    )
  ) {
    return;
  }

  emit("save", {
    config: toConfig(),
    password: form.password || undefined,
    mongoUriSecret: uriSecret,
    sshPassword: form.sshPassword || undefined,
    sshKeyPassphrase: form.sshKeyPassphrase || undefined,
  });
}
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <div
      class="modal connection-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="connection-dialog-title"
    >
      <header class="modal-header">
        <div>
          <h2 id="connection-dialog-title">{{ editing ? "编辑连接" : "新建连接" }}</h2>
          <p>
            {{
              form.driver === "sqlite"
                ? "连接本地 SQLite 数据库"
                : form.driver === "redis"
                  ? "连接 Redis 服务器"
                  : form.driver === "mongodb"
                    ? "连接 MongoDB 服务器"
                    : `连接 ${connectionTypeLabel} 数据库`
            }}
          </p>
        </div>
        <button class="icon-button" title="关闭" @click="emit('close')">
          <Icon name="close" />
        </button>
      </header>

      <div class="connection-form">
        <div class="form-grid">
          <label>
            连接名称
            <input v-model="form.name" placeholder="例如：本地开发库" />
          </label>
          <label class="type-field">
            数据库类型
            <div ref="typePicker" class="type-picker">
              <button
                ref="typeTrigger"
                type="button"
                class="type-trigger"
                :class="{ open: typeMenuOpen }"
                :title="connectionTypeLabel"
                :aria-label="`数据库类型：${connectionTypeLabel}`"
                aria-haspopup="listbox"
                :aria-expanded="typeMenuOpen"
                @click="toggleTypeMenu"
                @keydown.down.prevent="openTypeMenu"
                @keydown.up.prevent="openTypeMenu"
              >
                <DriverIcon
                  :driver="form.driver"
                  :flavor="form.flavor"
                  :size="18"
                />
                <span class="type-trigger-label">{{
                  connectionTypeLabel
                }}</span>
                <Icon
                  name="chevron-down"
                  :size="14"
                  class="type-trigger-chevron"
                />
              </button>
              <Teleport to="body">
                <div
                  v-if="typeMenuOpen"
                  ref="typeMenu"
                  class="type-menu"
                  role="listbox"
                  tabindex="-1"
                  aria-label="数据库类型"
                  :aria-activedescendant="
                    typeActiveId ? `type-option-${typeActiveId}` : undefined
                  "
                  :style="typeMenuStyle"
                  @keydown="onTypeMenuKeydown"
                >
                  <template v-for="group in typeGroups" :key="group.label">
                    <div class="type-menu-group">{{ group.label }}</div>
                    <button
                      v-for="choice in group.items"
                      :id="`type-option-${choice.id}`"
                      :key="choice.id"
                      type="button"
                      role="option"
                      class="type-menu-item"
                      :class="{
                        active: choice.id === typeActiveId,
                        selected: choice.id === connectionType,
                      }"
                      :aria-selected="choice.id === connectionType"
                      @mouseenter="typeActiveId = choice.id"
                      @click="selectType(choice.id)"
                    >
                      <DriverIcon
                        :driver="choice.driver"
                        :flavor="choice.flavor"
                        :size="18"
                      />
                      <span class="type-menu-label">{{ choice.label }}</span>
                      <Icon
                        v-if="choice.id === connectionType"
                        name="check"
                        :size="14"
                      />
                    </button>
                  </template>
                </div>
              </Teleport>
            </div>
          </label>

          <div v-if="form.driver === 'redis'" class="span-2 uri-mode-row">
            <span class="uri-mode-label">拓扑</span>
            <div class="segmented compact-segmented">
              <button
                type="button"
                class="segment"
                :class="{ active: form.redisMode === 'standalone' }"
                @click="setRedisMode('standalone')"
              >
                单机
              </button>
              <button
                type="button"
                class="segment"
                :class="{ active: form.redisMode === 'cluster' }"
                @click="setRedisMode('cluster')"
              >
                Cluster
              </button>
              <button
                type="button"
                class="segment"
                :class="{ active: form.redisMode === 'sentinel' }"
                @click="setRedisMode('sentinel')"
              >
                Sentinel
              </button>
            </div>
          </div>

          <div v-if="form.driver === 'mongodb'" class="span-2 uri-mode-row">
            <span class="uri-mode-label">连接方式</span>
            <div class="segmented compact-segmented">
              <button
                type="button"
                class="segment"
                :class="{ active: !form.mongoUriMode }"
                @click="setMongoUriMode(false)"
              >
                主机 / 端口
              </button>
              <button
                type="button"
                class="segment"
                :class="{ active: form.mongoUriMode }"
                @click="setMongoUriMode(true)"
              >
                连接串（URI / SRV）
              </button>
            </div>
          </div>

          <label v-if="form.driver === 'sqlite'" class="span-2">
            数据库文件
            <div class="file-row">
              <input v-model="form.file" placeholder="/path/to/database.db" />
              <button class="button ghost" @click="browse">选择文件</button>
            </div>
          </label>

          <template v-else-if="form.driver === 'mongodb' && form.mongoUriMode">
            <label class="span-2 mongo-uri-field">
              MongoDB 连接串
              <input
                v-model="form.mongoUri"
                type="text"
                spellcheck="false"
                autocomplete="off"
                :placeholder="mongoUriPlaceholder"
                @input="mongoUriDirty = true"
              />
            </label>
            <p class="hint span-2">
              支持 mongodb:// 多 host 与 mongodb+srv://。完整连接串只保存在钥匙串，配置文件中仅保留脱敏地址；URI / SRV 连接不能使用 SSH 隧道。
            </p>
            <p
              v-if="mongoUriSecretSaved && !mongoUriDirty"
              class="hint span-2"
            >
              已保存连接串，留空保持不变；修改连接串会替换已保存内容。
            </p>
            <div
              v-if="props.editing?.id && mongoUriSecretSaved"
              class="span-2 uri-secret-actions"
            >
              <button
                type="button"
                class="button ghost"
                @click="clearMongoUriSecret"
              >
                清除已保存连接串
              </button>
            </div>
            <label class="checkbox-row span-2">
              <input v-model="form.savePassword" type="checkbox" />
              {{ mongoUriStorageLabel }}
            </label>
          </template>

          <template v-else>
            <template v-if="!(form.driver === 'redis' && form.redisMode !== 'standalone')">
              <label>
                主机
                <input v-model="form.host" placeholder="127.0.0.1" />
              </label>
              <label>
                端口
                <input v-model.number="form.port" type="number" min="1" max="65535" />
              </label>
            </template>
            <label v-else class="span-2 redis-nodes">
              {{
                form.redisMode === "sentinel"
                  ? "Sentinel 节点（每行一个 host:port）"
                  : "Cluster 种子节点（每行一个 host:port）"
              }}
              <textarea
                v-model="form.redisNodes"
                rows="3"
                spellcheck="false"
                placeholder="10.0.0.1:6379&#10;10.0.0.2:6379&#10;10.0.0.3:6379"
              ></textarea>
            </label>
            <label
              v-if="form.driver === 'redis' && form.redisMode === 'sentinel'"
              class="span-2"
            >
              Sentinel Master 名称
              <input v-model="form.redisSentinelMaster" placeholder="mymaster" />
            </label>
            <label>
              {{ form.driver === "redis" || form.driver === "mongodb" ? "用户名（可选）" : "用户名" }}
              <input
                v-model="form.username"
                autocomplete="username"
                :placeholder="
                  form.driver === 'mongodb'
                    ? '留空表示无认证'
                    : form.driver === 'redis'
                      ? '留空使用 default'
                      : form.flavor === 'oceanbase'
                        ? 'root@租户名'
                        : 'root'
                "
              />
            </label>
            <label>
              密码
              <input
                v-model="form.password"
                type="password"
                autocomplete="current-password"
                :placeholder="passwordPlaceholder"
              />
            </label>
            <label v-if="!(form.driver === 'redis' && form.redisMode === 'cluster')">
              {{
                form.driver === "redis"
                  ? "数据库编号"
                  : form.driver === "mongodb"
                    ? "默认数据库（可选）"
                    : "数据库（可选）"
              }}
              <input
                v-model="form.database"
                :placeholder="
                  form.driver === 'redis'
                    ? '0'
                    : form.driver === 'postgres'
                      ? `留空使用 ${defaultDatabaseFor(form.driver, form.flavor) ?? 'postgres'}`
                      : form.driver === 'mongodb'
                        ? '留空使用 admin'
                        : '留空使用 mysql'
                "
              />
            </label>
            <p
              v-if="form.driver === 'redis' && form.redisMode !== 'standalone'"
              class="hint span-2"
            >
              {{
                form.redisMode === "cluster"
                  ? "Redis Cluster 只支持数据库 0，键浏览会通过 CLUSTER SLOTS 逐主节点 SCAN；Cluster / Sentinel 不支持 SSH 隧道。"
                  : "Sentinel 模式会自动发现当前 Master 并连接；Sentinel / Cluster 不支持 SSH 隧道。"
              }}
            </p>
            <p v-if="form.flavor === 'oceanbase'" class="hint span-2">
              OceanBase 使用 MySQL 兼容模式连接，直连默认端口 2881，经 OBProxy 连接通常使用 2883；用户名通常包含租户，例如 root@租户名。Oracle 模式暂不支持。
            </p>
            <p
              v-if="
                [
                  'opengauss',
                  'gaussdb',
                  'vastbase',
                  'mogdb',
                  'panweidb',
                  'gbase8c',
                  'kingbase',
                  'highgo',
                ].includes(form.flavor)
              "
              class="hint span-2"
            >
              openGauss 系默认使用私有 sha256 认证，金仓 / 瀚高安全版可能启用 SM3；当前驱动仅支持 md5 与标准 SCRAM-SHA-256。若测试连接提示认证失败，请让 DBA 改用 md5 / scram-sha-256 并重设密码。
            </p>
            <label v-if="form.driver === 'mongodb'">
              认证数据库（authSource）
              <input v-model="form.mongoAuthSource" placeholder="admin" />
            </label>
            <label>
              {{ form.driver === "redis" || form.driver === "mongodb" ? "TLS" : "SSL" }}
              <select v-model="form.sslMode">
                <option value="disabled">禁用</option>
                <option v-if="form.driver !== 'redis' && form.driver !== 'mongodb'" value="preferred">
                  优先使用
                </option>
                <option value="required">
                  {{ form.driver === "redis" ? "必须使用（TLS）" : "必须使用" }}
                </option>
                <template v-if="form.driver !== 'redis' && form.driver !== 'mongodb'">
                  <option value="verify-ca">验证 CA（verify-ca）</option>
                  <option value="verify-full">
                    完整验证（verify-full，含主机名）
                  </option>
                </template>
              </select>
            </label>
            <p
              v-if="
                form.driver !== 'redis' &&
                form.driver !== 'mongodb' &&
                (form.sslMode === 'preferred' || form.sslMode === 'required')
              "
              class="hint span-2"
            >
              「优先使用 / 必须使用」只加密连接、不校验证书，无法防御中间人攻击；生产环境建议选择「完整验证」并填写 CA 证书。
            </p>
            <p
              v-else-if="
                (form.driver === 'redis' || form.driver === 'mongodb') &&
                form.sslMode !== 'disabled'
              "
              class="hint span-2"
            >
              TLS 会使用系统根证书校验服务器证书与主机名；Redis 暂不支持自定义 CA。
            </p>
            <template
              v-if="
                form.driver !== 'redis' &&
                form.driver !== 'mongodb' &&
                (form.sslMode === 'verify-ca' ||
                  form.sslMode === 'verify-full')
              "
            >
              <label class="span-2">
                CA 证书
                <div class="file-row">
                  <input
                    v-model="form.sslCaPath"
                    placeholder="/path/to/ca.pem"
                  />
                  <button
                    type="button"
                    class="button ghost"
                    @click="browseTlsFile('ca')"
                  >
                    选择文件
                  </button>
                </div>
              </label>
            </template>
            <template v-if="form.driver !== 'redis' && form.driver !== 'mongodb' && form.sslMode !== 'disabled'">
              <label>
                客户端证书（可选）
                <div class="file-row">
                  <input
                    v-model="form.sslClientCertPath"
                    placeholder="client-cert.pem"
                  />
                  <button
                    type="button"
                    class="button ghost"
                    @click="browseTlsFile('cert')"
                  >
                    选择
                  </button>
                </div>
              </label>
              <label>
                客户端私钥（可选）
                <div class="file-row">
                  <input
                    v-model="form.sslClientKeyPath"
                    placeholder="client-key.pem"
                  />
                  <button
                    type="button"
                    class="button ghost"
                    @click="browseTlsFile('key')"
                  >
                    选择
                  </button>
                </div>
              </label>
            </template>
            <p
              v-if="
                form.driver !== 'redis' &&
                form.sshEnabled &&
                form.sslMode === 'verify-full'
              "
              class="hint span-2"
            >
              SSH 隧道会把数据库主机名变成 127.0.0.1，verify-full 可能因主机名与证书不匹配而失败；这种情况可先用 verify-ca。
            </p>
            <label class="checkbox-row span-2">
              <input v-model="form.savePassword" type="checkbox" />
              {{ passwordStorageLabel }}
            </label>
          </template>

          <label class="checkbox-row span-2">
            <input v-model="form.readOnly" type="checkbox" />
            只读连接（阻止写入）
          </label>

          <label>
            连接环境
            <select v-model="form.environment">
              <option value="">未标记</option>
              <option value="production">生产</option>
              <option value="staging">预发 / 测试</option>
              <option value="development">开发</option>
            </select>
          </label>
          <p
            v-if="form.environment === 'production'"
            class="hint span-2 environment-production-hint"
          >
            生产连接会显示红色警示条；危险 SQL 必须输入连接名二次确认。
          </p>

          <label>
            分组
            <input v-model="form.group" placeholder="例如：测试 / 生产（可留空）" />
          </label>
          <label>
            颜色
            <div class="color-row">
              <button
                v-for="color in palette"
                :key="color"
                class="color-swatch"
                :class="{ selected: form.color === color }"
                :style="{ background: color }"
                :title="color"
                @click="form.color = color"
              ></button>
            </div>
          </label>

          <p
            v-if="form.driver === 'mongodb' && form.mongoUriMode"
            class="hint span-2"
          >
            URI / SRV 连接请直接访问数据库；需要堡垒机时请使用主机 / 端口模式。
          </p>

          <template v-if="(form.driver === 'mysql' || form.driver === 'postgres' || form.driver === 'redis' || form.driver === 'mongodb') && !(form.driver === 'mongodb' && form.mongoUriMode) && !(form.driver === 'redis' && form.redisMode !== 'standalone')">
            <label class="checkbox-row span-2 ssh-toggle">
              <input v-model="form.sshEnabled" type="checkbox" />
              通过 SSH 隧道连接
            </label>

            <template v-if="form.sshEnabled">
              <label>
                SSH 主机
                <input v-model="form.sshHost" placeholder="bastion.example.com" />
              </label>
              <label>
                SSH 端口
                <input
                  v-model.number="form.sshPort"
                  type="number"
                  min="1"
                  max="65535"
                />
              </label>
              <label>
                SSH 用户名
                <input v-model="form.sshUsername" placeholder="root" />
              </label>
              <label>
                SSH 认证
                <select v-model="form.sshAuth">
                  <option value="key">私钥</option>
                  <option value="password">密码</option>
                </select>
              </label>
              <label v-if="form.sshAuth === 'key'" class="span-2">
                SSH 私钥
                <div class="file-row">
                  <input v-model="form.sshKeyPath" placeholder="~/.ssh/id_ed25519" />
                  <button class="button ghost" @click="browseKey">选择文件</button>
                </div>
              </label>
              <label v-else class="span-2">
                SSH 密码
                <input
                  v-model="form.sshPassword"
                  type="password"
                  autocomplete="current-password"
                  :placeholder="sshPasswordPlaceholder"
                />
              </label>
              <label v-if="form.sshAuth === 'key'" class="span-2">
                SSH 私钥口令
                <div class="file-row">
                  <input
                    v-model="form.sshKeyPassphrase"
                    type="password"
                    autocomplete="off"
                    :placeholder="sshKeyPassphrasePlaceholder"
                  />
                  <button
                    v-if="keyPassphraseSaved"
                    type="button"
                    class="button ghost"
                    @click="clearKeyPassphrase"
                  >
                    清除已保存
                  </button>
                </div>
              </label>
              <label
                v-if="form.sshAuth === 'key'"
                class="checkbox-row span-2"
              >
                <input v-model="form.saveSshKeyPassphrase" type="checkbox" />
                {{ keyPassphraseStorageLabel }}
              </label>
              <label
                v-if="form.sshAuth === 'password'"
                class="checkbox-row span-2"
              >
                <input v-model="form.saveSshPassword" type="checkbox" />
                {{ sshPasswordStorageLabel }}
              </label>
            </template>
          </template>
        </div>

        <p v-if="testMessage" class="message success">{{ testMessage }}</p>
        <p v-if="error" class="message error">{{ error }}</p>
      </div>

      <footer class="modal-footer">
        <button class="button ghost" :disabled="testing" @click="test">
          {{ testing ? "测试中…" : "测试连接" }}
        </button>
        <div class="spacer"></div>
        <button class="button ghost" @click="emit('close')">取消</button>
        <button class="button primary" @click="submit">
          {{ editing ? "保存" : "创建连接" }}
        </button>
      </footer>
    </div>
  </div>
</template>
