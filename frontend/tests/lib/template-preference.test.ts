import { expect, test } from 'bun:test';
import { defaultTemplate, saveDefaultTemplate, templateGroup } from '../../src/lib/template-preference';

test('a saved choice survives reloading and a missing template falls back to standard', () => {
  const prior = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
  const state = new Map<string, string>();
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: {
    getItem: (key: string) => state.get(key),
    setItem: (key: string, value: string) => state.set(key, value),
  } });
  try {
    const list = [{ id: 'standard_meeting' }, { id: 'engineering_incident' }];
    expect(defaultTemplate(list)).toBe('standard_meeting');
    saveDefaultTemplate('engineering_incident');
    expect(defaultTemplate(list)).toBe('engineering_incident');
    expect(defaultTemplate(list.slice(0, 1))).toBe('standard_meeting');
    expect(templateGroup(list[1].id)).toBe('Engineering');
    expect(templateGroup('custom_123')).toBe('General and custom');
  } finally {
    if (prior) Object.defineProperty(globalThis, 'localStorage', prior);
    else Reflect.deleteProperty(globalThis, 'localStorage');
  }
});
