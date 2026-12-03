/**
 * Masks credential literals before SQL or database errors are sent to an AI
 * provider. This mirrors `src-tauri/src/redact.rs` (which scrubs execution
 * history): the statement executed against the database is never modified,
 * only the copy included in the AI request.
 *
 * The scanner is dialect-agnostic: it tokenizes comments, string literals and
 * quoted identifiers, then masks the value that follows `IDENTIFIED BY` /
 * `IDENTIFIED WITH ... AS` and the password literal of `CREATE` / `ALTER`
 * `USER` / `ROLE` and `SET PASSWORD` statements. Ordinary queries such as
 * `SELECT password FROM users` are left untouched.
 */

type Token =
  | { kind: "word"; value: string }
  | { kind: "literal"; start: number; end: number }
  | { kind: "punct"; value: string };

function isWordChar(ch: string | undefined): boolean {
  return ch !== undefined && /[A-Za-z0-9_]/.test(ch);
}

/** Returns `[contentStart, contentEnd, tokenEnd]` for a dollar-quoted string. */
function dollarQuote(
  sql: string,
  start: number,
): [number, number, number] | null {
  let index = start + 1;
  const tagStart = index;
  while (index < sql.length && isWordChar(sql[index])) {
    index += 1;
  }
  if (index >= sql.length || sql[index] !== "$") {
    return null;
  }
  if (index > tagStart && !/[A-Za-z_]/.test(sql[tagStart])) {
    return null;
  }
  const tag = sql.slice(tagStart, index);
  const contentStart = index + 1;
  for (let cursor = contentStart; cursor < sql.length; cursor += 1) {
    if (sql[cursor] !== "$") {
      continue;
    }
    let close = cursor + 1;
    const closeTagStart = close;
    while (close < sql.length && isWordChar(sql[close])) {
      close += 1;
    }
    if (
      close < sql.length &&
      sql[close] === "$" &&
      sql.slice(closeTagStart, close) === tag
    ) {
      return [contentStart, cursor, close + 1];
    }
  }
  return null;
}

function tokenize(sql: string): Token[] {
  const tokens: Token[] = [];
  let index = 0;

  while (index < sql.length) {
    const ch = sql[index];
    if (/\s/.test(ch)) {
      index += 1;
      continue;
    }
    if (ch === "-" && sql[index + 1] === "-") {
      while (index < sql.length && sql[index] !== "\n") {
        index += 1;
      }
      continue;
    }
    if (ch === "/" && sql[index + 1] === "*") {
      index += 2;
      while (
        index + 1 < sql.length &&
        !(sql[index] === "*" && sql[index + 1] === "/")
      ) {
        index += 1;
      }
      index = Math.min(index + 2, sql.length);
      continue;
    }

    if (ch === "'" || ch === '"' || ch === "`") {
      const quote = ch;
      const contentStart = index + 1;
      let contentEnd = sql.length;
      index += 1;
      while (index < sql.length) {
        // MySQL treats both quote styles as string delimiters and allows
        // backslash escapes there; PostgreSQL doubles the quote instead.
        // Accepting both cannot hide a credential from the scan, it can only
        // make the literal longer.
        if (quote !== "`" && sql[index] === "\\") {
          index += 2;
          continue;
        }
        if (sql[index] === quote) {
          contentEnd = index;
          if (sql[index + 1] === quote) {
            index += 2;
            continue;
          }
          index += 1;
          break;
        }
        index += 1;
      }
      tokens.push({
        kind: "literal",
        start: contentStart,
        end: Math.min(contentEnd, sql.length),
      });
      continue;
    }

    if (ch === "[") {
      // SQLite accepts `[name]` as a quoted identifier.
      const contentStart = index + 1;
      let contentEnd = sql.length;
      index += 1;
      while (index < sql.length) {
        if (sql[index] === "]") {
          contentEnd = index;
          index += 1;
          break;
        }
        index += 1;
      }
      tokens.push({
        kind: "literal",
        start: contentStart,
        end: Math.min(contentEnd, sql.length),
      });
      continue;
    }

    if (ch === "$") {
      const quoted = dollarQuote(sql, index);
      if (quoted) {
        tokens.push({ kind: "literal", start: quoted[0], end: quoted[1] });
        index = quoted[2];
      } else {
        tokens.push({ kind: "punct", value: "$" });
        index += 1;
      }
      continue;
    }

    if (/[A-Za-z0-9_]/.test(ch)) {
      const start = index;
      while (index < sql.length && isWordChar(sql[index])) {
        index += 1;
      }
      tokens.push({
        kind: "word",
        value: sql.slice(start, index).toLowerCase(),
      });
      continue;
    }

    tokens.push({ kind: "punct", value: ch });
    index += 1;
  }

  return tokens;
}

function word(token: Token | undefined): string | null {
  return token && token.kind === "word" ? token.value : null;
}

function isWord(token: Token | undefined, expected: string): boolean {
  return word(token) === expected;
}

/** Returns the content span of the first quoted value, skipping MySQL-style
 * introducers such as `_utf8mb4'...'` or `E'...'`. */
function credentialValue(
  tokens: Token[],
  index: number,
): [number, number] | null {
  for (let step = 0; step < 3; step += 1) {
    const token = tokens[index];
    if (!token) {
      return null;
    }
    if (token.kind === "word") {
      if (
        token.value.startsWith("_") ||
        ["n", "e", "b", "x"].includes(token.value)
      ) {
        index += 1;
        continue;
      }
      return null;
    }
    if (token.kind === "literal") {
      return [token.start, token.end];
    }
    return null;
  }
  return null;
}

function isCredentialStatement(tokens: Token[]): boolean {
  const leading = tokens
    .filter((token): token is Extract<Token, { kind: "word" }> => token.kind === "word")
    .slice(0, 2)
    .map((token) => token.value);
  const [first, second] = leading;
  return (
    ((first === "create" || first === "alter") &&
      (second === "user" || second === "role")) ||
    (first === "set" && second === "password")
  );
}

function credentialLiterals(tokens: Token[]): Array<[number, number]> {
  const spans: Array<[number, number]> = [];

  // `IDENTIFIED BY '...'` (MySQL), optionally `IDENTIFIED WITH plugin BY`
  // or `IDENTIFIED WITH plugin AS 'hash'`. The sequence is unambiguous, so it
  // is recognized regardless of the leading statement keyword.
  tokens.forEach((token, index) => {
    if (!isWord(token, "identified")) {
      return;
    }
    for (
      let cursor = index + 1;
      cursor < tokens.length && cursor <= index + 6;
      cursor += 1
    ) {
      if (isWord(tokens[cursor], "by") || isWord(tokens[cursor], "as")) {
        const span = credentialValue(tokens, cursor + 1);
        if (span) {
          spans.push(span);
        }
        return;
      }
      const current = tokens[cursor];
      if (current.kind === "punct" && current.value === ";") {
        return;
      }
    }
  });

  // `PASSWORD '...'`, `PASSWORD = '...'`, `PASSWORD('...')` and the MySQL
  // `PASSWORD FOR user = '...'` form. Only credential-changing statements are
  // considered so a query like `SELECT * FROM users WHERE password = 'x'`
  // keeps its request context.
  if (!isCredentialStatement(tokens)) {
    return spans;
  }
  tokens.forEach((token, index) => {
    if (!isWord(token, "password")) {
      return;
    }
    const next = tokens[index + 1];
    if (next && next.kind === "punct" && (next.value === "=" || next.value === "(")) {
      const span = credentialValue(tokens, index + 2);
      if (span) {
        spans.push(span);
      }
      return;
    }
    if (next && next.kind === "word" && next.value === "for") {
      let depth = 0;
      for (let cursor = index + 2; cursor < tokens.length; cursor += 1) {
        const item = tokens[cursor];
        if (item.kind !== "punct") {
          continue;
        }
        if (item.value === "(") {
          depth += 1;
        } else if (item.value === ")") {
          depth = Math.max(0, depth - 1);
        } else if (item.value === ";" && depth === 0) {
          return;
        } else if (item.value === "=" && depth === 0) {
          const span = credentialValue(tokens, cursor + 1);
          if (span) {
            spans.push(span);
          }
          return;
        }
      }
      return;
    }
    const span = credentialValue(tokens, index + 1);
    if (span) {
      spans.push(span);
    }
  });
  return spans;
}

/** Masks credential literals in `sql` with `***`, keeping quotes and
 * statement structure intact. */
export function redactSqlSecrets(sql: string): string {
  const spans = credentialLiterals(tokenize(sql));
  if (!spans.length) {
    return sql;
  }
  spans.sort((left, right) => left[0] - right[0] || left[1] - right[1]);
  let output = "";
  let cursor = 0;
  for (const [start, end] of spans) {
    if (start < cursor || start > end || end > sql.length) {
      continue;
    }
    output += sql.slice(cursor, start);
    output += "***";
    cursor = end;
  }
  return output + sql.slice(cursor);
}

/** Error messages from some servers echo the offending SQL fragment, which can
 * include a password. Truncate at the credential keyword instead of trying to
 * parse the driver's nested quoting. */
export function redactErrorSecrets(error: string): string {
  const lower = error.toLowerCase();
  for (const marker of ["identified by", "identified with", "set password"]) {
    const index = lower.indexOf(marker);
    if (index >= 0) {
      const prefix = error.slice(0, index).trimEnd();
      return prefix ? `${prefix} [凭据已隐藏]` : "[凭据已隐藏]";
    }
  }
  return redactSqlSecrets(error);
}
