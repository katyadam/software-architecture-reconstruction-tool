import ts from 'typescript';
import type { Violation } from './protocol';

const ODATA_METHODS = new Set([
  'read', 'create', 'update', 'remove', 'callFunction', 'submitChanges',
]);

function getLine(sourceFile: ts.SourceFile, node: ts.Node): number {
  return sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile, false)).line + 1;
}

function getObjectProp(
  obj: ts.ObjectLiteralExpression,
  name: string,
): ts.PropertyAssignment | undefined {
  return obj.properties.find(
    (p): p is ts.PropertyAssignment =>
      ts.isPropertyAssignment(p) &&
      (ts.isIdentifier(p.name) || ts.isStringLiteral(p.name)) &&
      (ts.isIdentifier(p.name) ? p.name.text : (p.name as ts.StringLiteral).text) === name,
  );
}

function walkForBusyTrue(
  node: ts.Node,
  sourceFile: ts.SourceFile,
  violations: Violation[],
  callbackKind: string,
): void {
  if (
    ts.isCallExpression(node) &&
    ts.isPropertyAccessExpression(node.expression) &&
    node.expression.name.text === 'setBusy' &&
    node.arguments.length === 1 &&
    node.arguments[0].kind === ts.SyntaxKind.TrueKeyword
  ) {
    violations.push({
      rule: 'busy-in-callback',
      severity: callbackKind === 'error' ? 'error' : 'warning',
      message: `setBusy(true) inside ${callbackKind}: callback — UI stays busy when the request ${callbackKind === 'error' ? 'fails' : 'completes'}`,
      sourcePath: sourceFile.fileName,
      sourceLine: getLine(sourceFile, node),
    });
  }
  ts.forEachChild(node, (child) => walkForBusyTrue(child, sourceFile, violations, callbackKind));
}

function checkBusyInCallback(
  node: ts.CallExpression,
  sourceFile: ts.SourceFile,
  violations: Violation[],
): void {
  if (!ts.isPropertyAccessExpression(node.expression)) return;
  if (!ODATA_METHODS.has(node.expression.name.text)) return;

  const lastArg = node.arguments[node.arguments.length - 1];
  if (!lastArg || !ts.isObjectLiteralExpression(lastArg)) return;

  for (const kind of ['error', 'success'] as const) {
    const prop = getObjectProp(lastArg as ts.ObjectLiteralExpression, kind);
    if (!prop) continue;
    if (!ts.isFunctionExpression(prop.initializer) && !ts.isArrowFunction(prop.initializer)) continue;
    walkForBusyTrue(prop.initializer, sourceFile, violations, kind);
  }
}

function checkSyncXhr(
  node: ts.CallExpression,
  sourceFile: ts.SourceFile,
  violations: Violation[],
): void {
  const expr = node.expression;
  if (!ts.isPropertyAccessExpression(expr) || expr.name.text !== 'ajax') return;
  if (!ts.isIdentifier(expr.expression)) return;
  if (expr.expression.text !== 'jQuery' && expr.expression.text !== '$') return;

  for (const arg of node.arguments) {
    if (!ts.isObjectLiteralExpression(arg)) continue;
    const asyncProp = getObjectProp(arg as ts.ObjectLiteralExpression, 'async');
    if (asyncProp && asyncProp.initializer.kind === ts.SyntaxKind.FalseKeyword) {
      violations.push({
        rule: 'sync-xhr',
        severity: 'error',
        message: 'jQuery.ajax({ async: false }) — synchronous XHR blocks the UI thread and is deprecated',
        sourcePath: sourceFile.fileName,
        sourceLine: getLine(sourceFile, node),
      });
    }
  }
}

function checkODataNoErrorHandler(
  node: ts.CallExpression,
  sourceFile: ts.SourceFile,
  violations: Violation[],
): void {
  if (!ts.isPropertyAccessExpression(node.expression)) return;
  const method = node.expression.name.text;
  if (!ODATA_METHODS.has(method)) return;

  const lastArg = node.arguments[node.arguments.length - 1];
  // Only flag when an options object is explicitly passed but `error` is absent —
  // bare calls like model.read("/path") without options are not flagged.
  if (!lastArg || !ts.isObjectLiteralExpression(lastArg)) return;

  const hasError = !!(lastArg as ts.ObjectLiteralExpression).properties.find(
    (p) =>
      ts.isPropertyAssignment(p) &&
      ts.isIdentifier(p.name) &&
      p.name.text === 'error',
  );

  if (!hasError) {
    violations.push({
      rule: 'odata-no-error-handler',
      severity: 'warning',
      message: `OData .${method}() has options object without error: handler — failures will be silent`,
      sourcePath: sourceFile.fileName,
      sourceLine: getLine(sourceFile, node),
    });
  }
}

export function checkFile(code: string, sourcePath: string): Violation[] {
  const sourceFile = ts.createSourceFile(
    sourcePath,
    code,
    ts.ScriptTarget.ES2020,
    false,
    ts.ScriptKind.JS,
  );

  const violations: Violation[] = [];

  function visit(node: ts.Node): void {
    if (ts.isCallExpression(node)) {
      checkBusyInCallback(node, sourceFile, violations);
      checkSyncXhr(node, sourceFile, violations);
      checkODataNoErrorHandler(node, sourceFile, violations);
    }
    ts.forEachChild(node, visit);
  }

  visit(sourceFile);
  return violations;
}
