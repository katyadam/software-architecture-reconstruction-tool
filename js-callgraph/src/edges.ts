import ts from 'typescript';
import type { CallEdge, ModuleRecord } from './protocol';

const ODATA_METHODS = new Set([
  'read', 'create', 'update', 'remove', 'callFunction',
  'loadMetadata', 'attachMetadataLoaded', 'submitChanges',
  'resetChanges', 'refresh', 'setProperty', 'getProperty',
]);

function getLine(sourceFile: ts.SourceFile, node: ts.Node): number {
  return sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile, false)).line + 1;
}

function getReceiverText(expr: ts.Expression): string {
  if (ts.isIdentifier(expr)) return expr.text;
  if (ts.isPropertyAccessExpression(expr)) {
    return `${getReceiverText(expr.expression)}.${expr.name.text}`;
  }
  if (ts.isCallExpression(expr) && ts.isPropertyAccessExpression(expr.expression)) {
    return `${getReceiverText(expr.expression.expression)}.${expr.expression.name.text}()`;
  }
  return '(expr)';
}

function extractFromMethodBody(
  fnNode: ts.FunctionExpression | ts.ArrowFunction,
  callerModule: string,
  callerMethod: string,
  aliasToModule: Map<string, string>,
  sourceFile: ts.SourceFile,
  edges: CallEdge[],
): void {
  function visitCall(node: ts.Node): void {
    if (
      ts.isCallExpression(node) &&
      ts.isPropertyAccessExpression(node.expression)
    ) {
      const propAccess = node.expression as ts.PropertyAccessExpression;
      const calleeMethod = propAccess.name.text;

      if (ts.isIdentifier(propAccess.expression)) {
        const alias = (propAccess.expression as ts.Identifier).text;
        const calleeMod = aliasToModule.get(alias);
        if (calleeMod) {
          edges.push({
            callerModule,
            callerMethod,
            calleeAlias: alias,
            calleeMethod,
            sourcePath: sourceFile.fileName,
            sourceLine: getLine(sourceFile, node),
          });
        }
      }

      if (ODATA_METHODS.has(calleeMethod)) {
        const receiverText = getReceiverText(propAccess.expression);
        // Skip direct AMD alias calls already captured above
        if (!ts.isIdentifier(propAccess.expression) || !aliasToModule.has((propAccess.expression as ts.Identifier).text)) {
          edges.push({
            callerModule,
            callerMethod,
            calleeAlias: receiverText,
            calleeMethod,
            sourcePath: sourceFile.fileName,
            sourceLine: getLine(sourceFile, node),
          });
        }
      }
    }
    ts.forEachChild(node, visitCall);
  }
  visitCall(fnNode);
}

export function extractCallEdges(
  code: string,
  sourcePath: string,
  record: ModuleRecord,
): CallEdge[] {
  const sourceFile = ts.createSourceFile(
    sourcePath,
    code,
    ts.ScriptTarget.ES2020,
    false,
    ts.ScriptKind.JS,
  );

  const aliasToModule = new Map<string, string>(
    record.imports.map((imp) => [imp.alias, imp.path]),
  );

  const edges: CallEdge[] = [];

  function isControllerDefinition(node: ts.CallExpression): boolean {
    if (node.arguments.length < 2) return false;
    if (!ts.isStringLiteral(node.arguments[0])) return false;
    if (!ts.isObjectLiteralExpression(node.arguments[1])) return false;
    const expr = node.expression;
    if (!ts.isPropertyAccessExpression(expr)) return false;
    if (expr.name.text === 'extend') return true;
    if (
      expr.name.text === 'controller' &&
      ts.isPropertyAccessExpression(expr.expression) &&
      expr.expression.name.text === 'ui' &&
      ts.isIdentifier(expr.expression.expression) &&
      expr.expression.expression.text === 'sap'
    ) return true;
    return false;
  }

  function visitForExtend(node: ts.Node): void {
    if (ts.isCallExpression(node) && isControllerDefinition(node)) {
      const obj = node.arguments[1] as ts.ObjectLiteralExpression;
      for (const prop of obj.properties) {
        if (
          ts.isPropertyAssignment(prop) &&
          (ts.isIdentifier(prop.name) || ts.isStringLiteral(prop.name)) &&
          (ts.isFunctionExpression(prop.initializer) || ts.isArrowFunction(prop.initializer))
        ) {
          const methodName = ts.isIdentifier(prop.name)
            ? (prop.name as ts.Identifier).text
            : (prop.name as ts.StringLiteral).text;
          extractFromMethodBody(
            prop.initializer,
            record.modulePath,
            methodName,
            aliasToModule,
            sourceFile,
            edges,
          );
        }
      }
      return;
    }
    ts.forEachChild(node, visitForExtend);
  }

  visitForExtend(sourceFile);
  return edges;
}
