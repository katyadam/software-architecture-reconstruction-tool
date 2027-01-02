import { readFileSync } from 'fs';
import { join } from 'path';
import { checkFile } from '../src/checks';

const FIXTURES = join(__dirname, 'fixtures');

function readFixture(name: string): string {
  return readFileSync(join(FIXTURES, name), 'utf-8');
}

describe('checkFile — busy-in-callback', () => {
  it('flags setBusy(true) inside error: callback as error severity', () => {
    const code = readFixture('BusyErrorController.js');
    const violations = checkFile(code, 'BusyErrorController.js');
    const busy = violations.filter(v => v.rule === 'busy-in-callback');

    expect(busy.length).toBeGreaterThanOrEqual(1);
    const errorOne = busy.find(v => v.severity === 'error');
    expect(errorOne).toBeDefined();
    expect(errorOne!.message).toContain('error');
  });

  it('flags setBusy(true) inside success: callback as warning severity', () => {
    const code = `
      sap.ui.define([], function() {
        return {
          onLoad: function() {
            model.read("/X", { success: function() { view.setBusy(true); } });
          }
        };
      });
    `;
    const violations = checkFile(code, 'test.js');
    const busy = violations.filter(v => v.rule === 'busy-in-callback');
    expect(busy.some(v => v.severity === 'warning')).toBe(true);
  });

  it('does not flag setBusy(false) inside error: callback', () => {
    const code = `
      model.read("/X", { error: function() { view.setBusy(false); } });
    `;
    const violations = checkFile(code, 'test.js');
    expect(violations.filter(v => v.rule === 'busy-in-callback')).toHaveLength(0);
  });
});

describe('checkFile — sync-xhr', () => {
  it('flags jQuery.ajax({ async: false }) as error', () => {
    const code = readFixture('SyncAjaxController.js');
    const violations = checkFile(code, 'SyncAjaxController.js');
    const sync = violations.filter(v => v.rule === 'sync-xhr');

    expect(sync).toHaveLength(1);
    expect(sync[0].severity).toBe('error');
    expect(sync[0].sourceLine).toBeGreaterThan(0);
  });

  it('does not flag jQuery.ajax({ async: true })', () => {
    const code = `jQuery.ajax({ url: "/api", async: true });`;
    expect(checkFile(code, 'test.js').filter(v => v.rule === 'sync-xhr')).toHaveLength(0);
  });

  it('does not flag plain $.ajax without async property', () => {
    const code = `$.ajax({ url: "/api" });`;
    expect(checkFile(code, 'test.js').filter(v => v.rule === 'sync-xhr')).toHaveLength(0);
  });
});

describe('checkFile — odata-no-error-handler', () => {
  it('flags .read() with options object but no error: handler', () => {
    const code = readFixture('NoErrorHandlerController.js');
    const violations = checkFile(code, 'NoErrorHandlerController.js');
    const noErr = violations.filter(v => v.rule === 'odata-no-error-handler');

    expect(noErr).toHaveLength(1);
    expect(noErr[0].message).toContain('read');
  });

  it('does not flag .read() with both success: and error: handlers', () => {
    const code = `model.read("/X", { success: function(){}, error: function(){} });`;
    expect(checkFile(code, 'test.js').filter(v => v.rule === 'odata-no-error-handler')).toHaveLength(0);
  });

  it('does not flag bare .read() with no options object', () => {
    const code = `model.read("/X");`;
    expect(checkFile(code, 'test.js').filter(v => v.rule === 'odata-no-error-handler')).toHaveLength(0);
  });
});
