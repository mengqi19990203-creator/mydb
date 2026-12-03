/**
 * CSV / spreadsheet formula-injection (CWE-1236) protection.
 *
 * A malicious database value such as `=HYPERLINK("http://evil")` or an old
 * DDE payload (`+cmd|' /C calc'!A0`) is executed when the exported file is
 * opened in Excel / Numbers / LibreOffice. We prefix such text with an
 * apostrophe so spreadsheets keep it as text.
 *
 * Only real text values are touched: numeric values and numeric-looking text
 * (`+8613800138000`, `-5`, `1.5`) stay untouched so common phone numbers and
 * negative numbers keep their original form.
 */
const STORAGE_KEY = "mydb.csvFormulaGuard.v1";

export function loadCsvFormulaGuard(): boolean {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    return raw === null ? true : raw === "1";
  } catch {
    return true;
  }
}

export function saveCsvFormulaGuard(enabled: boolean): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, enabled ? "1" : "0");
  } catch {
    // The session keeps working with the previous value.
  }
}

const FORMULA_START = /^[=+\-@\t\r]/;
const PLAIN_NUMBER = /^[+-]?\d+(?:\.\d+)?$/;

export function guardFormulaText(
  text: string,
  value: unknown,
  enabled: boolean,
): string {
  if (!enabled || typeof value !== "string") return text;
  if (!FORMULA_START.test(text) || PLAIN_NUMBER.test(text)) return text;
  return `'${text}`;
}

/// One-off clipboard value: reads the saved setting so a single copied cell is
/// guarded even when the caller has no settings state. Bulk copies should load
/// `loadCsvFormulaGuard()` once and call `guardFormulaText` directly.
export function guardedClipboardText(text: string, value: unknown): string {
  return guardFormulaText(text, value, loadCsvFormulaGuard());
}
