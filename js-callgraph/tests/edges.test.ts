import { readFileSync } from 'fs';
import { join } from 'path';
import { extractModuleRecord } from '../src/amd';
import { extractCallEdges } from '../src/edges';

const FIXTURES = join(__dirname, 'fixtures');
const SIMPLE_PATH = join(FIXTURES, 'SimpleController.js');

function readFixture(name: string): string {
  return readFileSync(join(FIXTURES, name), 'utf-8');
}

describe('extractCallEdges', () => {
  it('records a direct AMD alias call', () => {
    const code = readFixture('SimpleController.js');
    const record = extractModuleRecord(code, SIMPLE_PATH, 'controller/Simple.js')!;
    const edges = extractCallEdges(code, SIMPLE_PATH, record);

    const direct = edges.find(
      (e) => e.calleeAlias === 'ODataModel' && e.calleeMethod === 'create',
    );
    expect(direct).toBeDefined();
    expect(direct!.callerMethod).toBe('onPress');
    expect(direct!.callerModule).toBe('controller/Simple');
  });

  it('records an OData method call on an indirect receiver (this.getView().getModel().read)', () => {
    const code = readFixture('SimpleController.js');
    const record = extractModuleRecord(code, SIMPLE_PATH, 'controller/Simple.js')!;
    const edges = extractCallEdges(code, SIMPLE_PATH, record);

    const odata = edges.find(
      (e) => e.calleeMethod === 'read' && e.callerMethod === 'onInit',
    );
    expect(odata).toBeDefined();
    expect(odata!.callerModule).toBe('controller/Simple');
  });

  it('returns no edges for a controller with no calls', () => {
    const code = readFixture('EmptyController.js');
    const record = extractModuleRecord(code, join(FIXTURES, 'EmptyController.js'), 'controller/Empty.js')!;
    const edges = extractCallEdges(code, join(FIXTURES, 'EmptyController.js'), record);

    expect(edges).toHaveLength(0);
  });

  it('source line is a positive integer', () => {
    const code = readFixture('SimpleController.js');
    const record = extractModuleRecord(code, SIMPLE_PATH, 'controller/Simple.js')!;
    const edges = extractCallEdges(code, SIMPLE_PATH, record);

    for (const e of edges) {
      expect(e.sourceLine).toBeGreaterThan(0);
    }
  });
});
