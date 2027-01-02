import { readFileSync } from 'fs';
import { join } from 'path';
import { extractModuleRecord } from '../src/amd';

const FIXTURES = join(__dirname, 'fixtures');

function readFixture(name: string): string {
  return readFileSync(join(FIXTURES, name), 'utf-8');
}

describe('extractModuleRecord', () => {
  it('extracts className, methods, and imports from a SAPUI5 controller', () => {
    const code = readFixture('SimpleController.js');
    const record = extractModuleRecord(code, 'SimpleController.js', 'controller/Simple.js');

    expect(record).not.toBeNull();
    expect(record!.className).toBe('com.example.controller.Simple');
    expect(record!.methods).toEqual(['onInit', 'onPress']);
    expect(record!.imports).toHaveLength(2);
    expect(record!.imports[0]).toEqual({ path: 'sap/ui/core/mvc/Controller', alias: 'Controller' });
    expect(record!.imports[1]).toEqual({ path: 'sap/ui/model/odata/v2/ODataModel', alias: 'ODataModel' });
  });

  it('uses path segment as alias when factory has no params (Variant B)', () => {
    const code = `sap.ui.define(["sap/m/Button"], function() {});`;
    const record = extractModuleRecord(code, 'x.js', 'x.js');

    expect(record).not.toBeNull();
    expect(record!.imports[0].alias).toBe('Button');
  });

  it('sets modulePath from relativePath without .js extension', () => {
    const code = readFixture('SimpleController.js');
    const record = extractModuleRecord(code, 'Simple.js', 'controller/Simple.js');

    expect(record!.modulePath).toBe('controller/Simple');
  });

  it('returns null for non-AMD files', () => {
    const code = readFixture('NonAmd.js');
    const record = extractModuleRecord(code, 'NonAmd.js', 'NonAmd.js');

    expect(record).toBeNull();
  });

  it('handles sap.ui.controller("Name", {...}) legacy pattern', () => {
    const code = readFixture('LegacyController.js');
    const record = extractModuleRecord(code, 'Legacy.js', 'controller/Legacy.js');

    expect(record).not.toBeNull();
    expect(record!.className).toBe('com.example.controller.Legacy');
    expect(record!.methods).toEqual(['onInit', 'onPress']);
  });

  it('records a record with no methods for empty controller', () => {
    const code = readFixture('EmptyController.js');
    const record = extractModuleRecord(code, 'Empty.js', 'controller/Empty.js');

    expect(record).not.toBeNull();
    expect(record!.className).toBe('com.example.controller.Empty');
    expect(record!.methods).toEqual(['onInit']);
  });
});
