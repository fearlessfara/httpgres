export type IsolationLevel =
  | "ReadUncommitted"
  | "ReadCommitted"
  | "RepeatableRead"
  | "Serializable";

export type FetchLike = (
  input: string,
  init?: RequestInit,
) => Promise<Response>;

export type Field = {
  name: string;
  dataTypeID: number;
  tableID?: number;
  columnID?: number;
  dataTypeSize?: number;
  dataTypeModifier?: number;
  format?: string;
};

export type FullQueryResult<Row = Record<string, unknown>> = {
  fields: Field[];
  rows: Row[];
  command: string;
  rowCount: number | null;
  rowAsArray: boolean;
};

export type QueryOptions = {
  arrayMode?: boolean;
  fullResults?: boolean;
  fetchOptions?: RequestInit;
  signal?: AbortSignal;
};

export type TransactionOptions = QueryOptions & {
  isolationLevel?: IsolationLevel;
  readOnly?: boolean;
  deferrable?: boolean;
};

export type HttpgresOptions = TransactionOptions & {
  /** Gateway HTTP(S) origin or full `/sql` URL. Default: derived from connection string host. */
  endpoint?: string;
  /** Override Fetch implementation (Workers, undici, custom). */
  fetch?: FetchLike;
};

export type ParameterizedQuery = {
  query: string;
  params: unknown[];
};
