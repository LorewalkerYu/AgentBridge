import assert from 'node:assert/strict'
import test from 'node:test'
import { bindingOf, canDispatch } from '../src/bindings.ts'

test('only the intended directory persists, verification is connection-local', () => {
  const cwd='d:\\Project\\Demo'
  const stored=bindingOf({id:'2',alias:'QA',source:'mcp',cwd,reportedCwd:'d:\\Other',cwdStatus:'mismatch'})
  assert.deepEqual(stored,{id:'2',alias:'QA',source:'mcp',cwd})
  for(const state of ['specified','checking','mismatch','unconfirmed',undefined]) assert.equal(canDispatch(cwd,state),false)
  assert.equal(canDispatch(cwd,'verified'),true)
  assert.equal(canDispatch(undefined,'unknown'),true)
})

test('old bindings and unrecognized origins never infer a source from the alias', () => {
  const previous = {id:'1', alias:'助手 00112233'}
  assert.deepEqual(bindingOf(previous), {...previous, source:'unknown'})
  assert.equal(bindingOf({...previous, source:'external'}).source, 'unknown')
})

test('connection state and message history are excluded, source survives reload and rename', () => {
  for (const source of ['manual','mcp','unknown']) {
    const live = {id:'2', alias:'Review', source, messages:[{text:'private'}], connected:true}
    const stored = JSON.stringify(bindingOf(live))
    assert.deepEqual(JSON.parse(stored), {id:live.id, alias:live.alias, source})
    const renamed = bindingOf({...JSON.parse(stored), alias:'New name'})
    assert.equal(renamed.source, source)
  }
})
test('session preferences keep default order and exclude live models and approvals',()=>{
  const stored={id:'a',alias:'demo',source:'manual',allowedModels:['b','a']}
  const live={...stored,models:{available:['a','b','c'],current:'c'},messages:[{approval:{id:'secret'}}]}
  assert.deepEqual(bindingOf(live),stored)
  assert.deepEqual(bindingOf(JSON.parse(JSON.stringify(bindingOf(live)))),stored)
})
