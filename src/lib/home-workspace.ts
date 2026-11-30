import type { ConnectionConfig } from "./types";

export interface RecentConnectionEntry {
  connectionId: string;
  usedAt: number;
}

export interface RecentObjectEntry {
  connectionId: string;
  database: string;
  schema: string;
  name: string;
  kind: string;
  openedAt: number;
}

/** A connection row rendered on the home workspace. */
export interface HomeConnectionItem {
  connection: ConnectionConfig;
  target: string;
  favorite: boolean;
}

/** A recently opened table / view rendered on the home workspace. */
export interface HomeObjectItem {
  entry: RecentObjectEntry;
  connectionName: string;
  scopeLabel: string;
}

export const RECENT_CONNECTIONS_KEY = "mydb.recentConnections.v1";
export const FAVORITE_CONNECTIONS_KEY = "mydb.favoriteConnections.v1";
export const RECENT_OBJECTS_KEY = "mydb.recentObjects.v1";

export const RECENT_CONNECTIONS_LIMIT = 20;
export const RECENT_OBJECTS_LIMIT = 20;
export const FAVORITE_CONNECTIONS_LIMIT = 50;

/** How many entries the home page shows in each section. */
export const HOME_RECENT_CONNECTIONS = 5;
export const HOME_RECENT_OBJECTS = 8;
export const HOME_RECENT_SQL = 5;

interface StoredItems<T> {
  version?: number;
  items?: T[];
}

function readItems<T>(
  key: string,
  validate: (value: unknown) => T | null,
  limit: number,
): T[] {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as StoredItems<unknown>;
    if (!parsed || parsed.version !== 1 || !Array.isArray(parsed.items)) {
      return [];
    }
    const items: T[] = [];
    for (const value of parsed.items) {
      const item = validate(value);
      if (item) items.push(item);
      if (items.length >= limit) break;
    }
    return items;
  } catch {
    return [];
  }
}

function writeItems<T>(key: string, items: T[]): void {
  try {
    window.localStorage.setItem(
      key,
      JSON.stringify({ version: 1, items }),
    );
  } catch {
    // Local storage may be unavailable; in-memory state still works.
  }
}

function scopePart(value: string | null | undefined): string {
  return value?.trim() ?? "";
}

function validRecentConnection(value: unknown): RecentConnectionEntry | null {
  if (!value || typeof value !== "object") return null;
  const item = value as Record<string, unknown>;
  if (typeof item.connectionId !== "string" || !item.connectionId) {
    return null;
  }
  if (typeof item.usedAt !== "number" || !Number.isFinite(item.usedAt)) {
    return null;
  }
  return { connectionId: item.connectionId, usedAt: item.usedAt };
}

function validRecentObject(value: unknown): RecentObjectEntry | null {
  if (!value || typeof value !== "object") return null;
  const item = value as Record<string, unknown>;
  const fields = ["connectionId", "database", "schema", "name", "kind"];
  if (fields.some((field) => typeof item[field] !== "string")) return null;
  if (typeof item.openedAt !== "number" || !Number.isFinite(item.openedAt)) {
    return null;
  }
  const entry: RecentObjectEntry = {
    connectionId: String(item.connectionId),
    database: String(item.database),
    schema: String(item.schema),
    name: String(item.name),
    kind: String(item.kind),
    openedAt: item.openedAt,
  };
  if (!entry.connectionId || !entry.name || !entry.kind) return null;
  return entry;
}

function validFavorite(value: unknown): string | null {
  return typeof value === "string" && value ? value : null;
}

export function loadRecentConnections(): RecentConnectionEntry[] {
  const seen = new Set<string>();
  return readItems(RECENT_CONNECTIONS_KEY, validRecentConnection, RECENT_CONNECTIONS_LIMIT)
    .filter((item) => {
      if (seen.has(item.connectionId)) return false;
      seen.add(item.connectionId);
      return true;
    })
    .sort((left, right) => right.usedAt - left.usedAt);
}

export function saveRecentConnections(
  items: RecentConnectionEntry[],
): void {
  writeItems(
    RECENT_CONNECTIONS_KEY,
    items.slice(0, RECENT_CONNECTIONS_LIMIT),
  );
}

export function recordRecentConnection(
  items: readonly RecentConnectionEntry[],
  connectionId: string,
  now = Date.now(),
): RecentConnectionEntry[] {
  return [
    { connectionId, usedAt: now },
    ...items.filter((item) => item.connectionId !== connectionId),
  ].slice(0, RECENT_CONNECTIONS_LIMIT);
}

export function loadFavoriteConnections(): string[] {
  const seen = new Set<string>();
  return readItems(
    FAVORITE_CONNECTIONS_KEY,
    validFavorite,
    FAVORITE_CONNECTIONS_LIMIT,
  ).filter((id) => {
    if (seen.has(id)) return false;
    seen.add(id);
    return true;
  });
}

export function saveFavoriteConnections(ids: string[]): void {
  writeItems(
    FAVORITE_CONNECTIONS_KEY,
    ids.slice(0, FAVORITE_CONNECTIONS_LIMIT),
  );
}

export function toggleFavoriteConnection(
  ids: readonly string[],
  connectionId: string,
): string[] {
  if (ids.includes(connectionId)) {
    return ids.filter((id) => id !== connectionId);
  }
  return [...ids, connectionId].slice(0, FAVORITE_CONNECTIONS_LIMIT);
}

export function recentObjectKey(entry: RecentObjectEntry): string {
  return [
    entry.connectionId,
    scopePart(entry.database),
    scopePart(entry.schema),
    entry.kind,
    entry.name,
  ].join("\u0001");
}

export function loadRecentObjects(): RecentObjectEntry[] {
  const seen = new Set<string>();
  return readItems(RECENT_OBJECTS_KEY, validRecentObject, RECENT_OBJECTS_LIMIT)
    .filter((entry) => {
      const key = recentObjectKey(entry);
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    })
    .sort((left, right) => right.openedAt - left.openedAt);
}

export function saveRecentObjects(items: RecentObjectEntry[]): void {
  writeItems(RECENT_OBJECTS_KEY, items.slice(0, RECENT_OBJECTS_LIMIT));
}

export function recordRecentObject(
  items: readonly RecentObjectEntry[],
  candidate: Omit<RecentObjectEntry, "openedAt">,
  now = Date.now(),
): RecentObjectEntry[] {
  const entry: RecentObjectEntry = {
    connectionId: candidate.connectionId,
    database: scopePart(candidate.database),
    schema: scopePart(candidate.schema),
    name: candidate.name,
    kind: candidate.kind,
    openedAt: now,
  };
  const key = recentObjectKey(entry);
  return [
    entry,
    ...items.filter((item) => recentObjectKey(item) !== key),
  ].slice(0, RECENT_OBJECTS_LIMIT);
}
