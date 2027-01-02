import { expect, test } from 'bun:test';
import { auditPrecondition } from '../src/app/meet-ops/r10-f27/checkpoint';

test('new chains need explicit initialization and existing chains require a digest', () => {
  expect(auditPrecondition('', true)).toBe('0'.repeat(64));
  expect(auditPrecondition('AB'.repeat(32), false)).toBe('ab'.repeat(32));
  expect(() => auditPrecondition('', false)).toThrow();
  expect(() => auditPrecondition('0'.repeat(64), false)).toThrow();
  expect(() => auditPrecondition('b'.repeat(64), true)).toThrow();
  expect(() => auditPrecondition('x'.repeat(64), false)).toThrow();
});
