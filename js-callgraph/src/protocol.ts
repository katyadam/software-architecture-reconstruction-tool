export interface Import {
  path: string;
  alias: string;
}

export interface ModuleRecord {
  modulePath: string;
  sourcePath: string;
  className: string;
  methods: string[];
  imports: Import[];
}

export interface CallEdge {
  callerModule: string;
  callerMethod: string;
  calleeAlias: string;
  calleeMethod: string;
  sourcePath: string;
  sourceLine: number;
}

export interface Violation {
  rule: string;
  severity: 'error' | 'warning';
  message: string;
  sourcePath: string;
  sourceLine: number;
}

export type JsStatus = 'ok' | 'failed';

export interface JsCallGraphOutcome {
  schema_version: 1;
  provider_id: 'js-typescript';
  status: JsStatus;
  source_root: string;
  edges: CallEdge[];
  modules: ModuleRecord[];
  violations: Violation[];
  diagnostics: string[];
}
