import { secureGetItem, secureSetItem } from "./secure-storage";

export interface SqlFileRoot {
  path: string;
  name: string;
  addedAt: number;
}

export interface SqlFileBookmark {
  path: string;
  name: string;
  addedAt: number;
}

export interface SavedSqlFolder {
  id: string;
  name: string;
}

export interface SavedSqlItem {
  id: string;
  title: string;
  sql: string;
  folderId: string | null;
  updatedAt: number;
}

const ROOTS_KEY = "mydb.sqlFileRoots.v1";
const BOOKMARKS_KEY = "mydb.sqlFileBookmarks.v1";
const LIBRARY_KEY = "mydb.savedSql.v1";

function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

function readArray<T>(key: string): T[] {
  try {
    const raw = secureGetItem(key);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as unknown;
    return Array.isArray(parsed) ? (parsed as T[]) : [];
  } catch {
    return [];
  }
}

function writeArray(key: string, value: unknown): void {
  try {
    secureSetItem(key, JSON.stringify(value));
  } catch {
    // Local storage may be unavailable; the panel still works in memory.
  }
}

export function loadSqlFileRoots(): SqlFileRoot[] {
  return readArray<SqlFileRoot>(ROOTS_KEY).filter(
    (root) => root && typeof root.path === "string" && root.path.length > 0,
  );
}

export function saveSqlFileRoots(roots: SqlFileRoot[]): void {
  writeArray(ROOTS_KEY, roots);
}

export function addSqlFileRoot(roots: SqlFileRoot[], path: string): SqlFileRoot[] {
  if (roots.some((root) => root.path === path)) return roots;
  const next = [...roots, { path, name: fileName(path), addedAt: Date.now() }];
  saveSqlFileRoots(next);
  return next;
}

export function removeSqlFileRoot(
  roots: SqlFileRoot[],
  path: string,
): SqlFileRoot[] {
  const next = roots.filter((root) => root.path !== path);
  saveSqlFileRoots(next);
  return next;
}

export function loadSqlFileBookmarks(): SqlFileBookmark[] {
  return readArray<SqlFileBookmark>(BOOKMARKS_KEY).filter(
    (item) => item && typeof item.path === "string" && item.path.length > 0,
  );
}

export function saveSqlFileBookmarks(bookmarks: SqlFileBookmark[]): void {
  writeArray(BOOKMARKS_KEY, bookmarks);
}

export function addSqlFileBookmark(
  bookmarks: SqlFileBookmark[],
  path: string,
): SqlFileBookmark[] {
  if (bookmarks.some((item) => item.path === path)) return bookmarks;
  const next = [
    ...bookmarks,
    { path, name: fileName(path), addedAt: Date.now() },
  ];
  saveSqlFileBookmarks(next);
  return next;
}

export function removeSqlFileBookmark(
  bookmarks: SqlFileBookmark[],
  path: string,
): SqlFileBookmark[] {
  const next = bookmarks.filter((item) => item.path !== path);
  saveSqlFileBookmarks(next);
  return next;
}

interface StoredLibrary {
  folders: SavedSqlFolder[];
  items: SavedSqlItem[];
}

export function loadSavedSqlLibrary(): StoredLibrary {
  const parsed = readArray<unknown>(LIBRARY_KEY);
  // The library is stored as [version, folders, items] to keep one key.
  if (parsed.length === 3 && parsed[0] === 1) {
    const folders = Array.isArray(parsed[1]) ? (parsed[1] as SavedSqlFolder[]) : [];
    const items = Array.isArray(parsed[2]) ? (parsed[2] as SavedSqlItem[]) : [];
    return {
      folders: folders.filter(
        (folder) => folder && typeof folder.id === "string" && typeof folder.name === "string",
      ),
      items: items.filter(
        (item) => item && typeof item.id === "string" && typeof item.sql === "string",
      ),
    };
  }
  return { folders: [], items: [] };
}

export function saveSavedSqlLibrary(library: StoredLibrary): void {
  writeArray(LIBRARY_KEY, [1, library.folders, library.items]);
}

export function newSavedSqlId(): string {
  return `saved-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}
