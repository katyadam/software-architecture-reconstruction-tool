import ts from 'typescript';
import type { Import, ModuleRecord } from './protocol';

function isAmdCall(node: ts.CallExpression): boolean {
  const expr = node.expression;
  if (!ts.isPropertyAccessExpression(expr)) return false;
  if (expr.name.text !== 'define' && expr.name.text !== 'require') return false;
  const obj = expr.expression;
  if (!ts.isPropertyAccessExpression(obj)) return false;
  if (obj.name.text !== 'ui') return false;
  const root = obj.expression;
  return ts.isIdentifier(root) && root.text === 'sap';
}

function extractImports(
  depArray: ts.Expression | undefined,
  factory: ts.Expression | undefined,
): Import[] {
  if (!depArray || !ts.isArrayLiteralExpression(depArray)) return [];

  const paths = depArray.elements
    .filter((e): e is ts.StringLiteral => ts.isStringLiteral(e))
    .map((s) => s.text);

  const params: string[] = [];
  if (factory && (ts.isFunctionExpression(factory) || ts.isArrowFunction(factory))) {
    for (const param of factory.parameters) {
      if (ts.isIdentifier(param.name)) {
        params.push(param.name.text);
      }
    }
  }

  return paths.map((path, i) => ({
    path,
    alias: params[i] ?? path.split('/').pop() ?? path,
  }));
}

interface ExtendInfo {
  className: string;
  methods: string[];
}

function findExtendCall(node: ts.Node): ExtendInfo | null {
  let result: ExtendInfo | null = null;

  function walk(n: ts.Node): void {
    if (result) return;
    if (ts.isCallExpression(n) && n.arguments.length >= 2 && ts.isStringLiteral(n.arguments[0]) && ts.isObjectLiteralExpression(n.arguments[1])) {
      const expr = n.expression;
      const isExtend =
        ts.isPropertyAccessExpression(expr) && expr.name.text === 'extend';
      const isSapUiController =
        ts.isPropertyAccessExpression(expr) &&
        expr.name.text === 'controller' &&
        ts.isPropertyAccessExpression(expr.expression) &&
        expr.expression.name.text === 'ui' &&
        ts.isIdentifier(expr.expression.expression) &&
        expr.expression.expression.text === 'sap';
      if (isExtend || isSapUiController) {
        const className = (n.arguments[0] as ts.StringLiteral).text;
        const obj = n.arguments[1] as ts.ObjectLiteralExpression;
        const methods: string[] = [];
        for (const prop of obj.properties) {
          if (
            ts.isPropertyAssignment(prop) &&
            (ts.isIdentifier(prop.name) || ts.isStringLiteral(prop.name)) &&
            (ts.isFunctionExpression(prop.initializer) || ts.isArrowFunction(prop.initializer))
          ) {
            const name = ts.isIdentifier(prop.name)
              ? (prop.name as ts.Identifier).text
              : (prop.name as ts.StringLiteral).text;
            methods.push(name);
          }
        }
        result = { className, methods };
        return;
      }
    }
    ts.forEachChild(n, walk);
  }

  walk(node);
  return result;
}

export function extractModuleRecord(
  code: string,
  sourcePath: string,
  relativePath: string,
): ModuleRecord | null {
  const sourceFile = ts.createSourceFile(
    sourcePath,
    code,
    ts.ScriptTarget.ES2020,
    false,
    ts.ScriptKind.JS,
  );

  let record: ModuleRecord | null = null;

  function visit(node: ts.Node): void {
    if (record) return;
    if (ts.isCallExpression(node) && isAmdCall(node)) {
      const [depArray, factory] = node.arguments as unknown as [
        ts.Expression | undefined,
        ts.Expression | undefined,
      ];
      const imports = extractImports(depArray, factory);
      const extendInfo = factory ? findExtendCall(factory) : null;
      record = {
        modulePath: relativePath.replace(/\\/g, '/').replace(/\.js$/, ''),
        sourcePath: relativePath.replace(/\\/g, '/'),
        className: extendInfo?.className ?? '',
        methods: extendInfo?.methods ?? [],
        imports,
      };
      return;
    }
    ts.forEachChild(node, visit);
  }

  visit(sourceFile);
  return record;
}
