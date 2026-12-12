import type { ParameterizedQuery } from "./types.js";

/** Marker for trusted raw SQL fragments (identifiers, etc.). */
export class UnsafeRawSql {
  constructor(public readonly value: string) {}
}

/**
 * Tagged-template SQL fragment. Nested templates compose into one query with
 * remapped `$n` placeholders (Neon-compatible pattern).
 */
export class SqlTemplate {
  readonly strings: TemplateStringsArray;
  readonly values: unknown[];

  constructor(strings: TemplateStringsArray, values: unknown[]) {
    this.strings = strings;
    this.values = values;
  }

  toParameterizedQuery(): ParameterizedQuery {
    let query = "";
    const params: unknown[] = [];

    for (let i = 0; i < this.strings.length; i++) {
      query += this.strings[i];
      if (i >= this.values.length) continue;

      const value = this.values[i];
      if (value instanceof UnsafeRawSql) {
        query += value.value;
      } else if (value instanceof SqlTemplate) {
        const nested = value.toParameterizedQuery();
        const offset = params.length;
        query += nested.query.replace(/\$(\d+)/g, (_, n: string) => {
          return `$${Number(n) + offset}`;
        });
        params.push(...nested.params);
      } else {
        params.push(value);
        query += `$${params.length}`;
      }
    }

    return { query, params };
  }
}
