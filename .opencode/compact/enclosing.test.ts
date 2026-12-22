import assert from "node:assert/strict"
import { mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import path from "node:path"
import test from "node:test"
import { enclosing, enclosingNote } from "./enclosing.ts"

const at = (source: string, needle: string) => {
  const lines = source.split("\n")
  return enclosing(lines,lines.findIndex(line => line.includes(needle)))
}

test("Python: methods, long signatures, nested functions and the top level", () => {
  const source = `class Kit(Base):
    limit = HERE_CLASS
    def go(
        self,
        value: int = 3,
    ) -> int:
        """Text.
        """
        # note
        if value:
            return HERE_BODY
        def inner():
            HERE_INNER
def top(): pass
HERE_TOP = 1
if x:
    HERE_IF
`
  assert.equal(at(source,"HERE_BODY"),"Kit.go")
  assert.equal(at(source,"HERE_INNER"),"Kit.go.inner")
  assert.equal(at(source,"HERE_CLASS"),"Kit")
  assert.equal(at(source,"HERE_TOP"),undefined)
  assert.equal(at(source,"HERE_IF"),undefined)
  assert.equal(at(source,"def top"),undefined)
  assert.equal(at(source,"def go"),"Kit")
})

test("TypeScript: methods and arrows, but not calls that look like methods", () => {
  const source = `export class Store<T> {
  private async load(id: string): Promise<T> {
    if (id) {
      HERE_METHOD
    }
  }
}
export const run = async (x: number) => {
  each(x, () => {
    HERE_ARROW
  })
}
describe(name, () => {
  it(other, () => {
    HERE_CALLBACK
  })
})
`
  assert.equal(at(source,"HERE_METHOD"),"Store.load")
  assert.equal(at(source,"HERE_ARROW"),"run")
  assert.equal(at(source,"HERE_CALLBACK"),undefined)
})

test("Rust, Go and Java", () => {
  assert.equal(at("impl<T: Copy> Show for Kit<T> {\n    pub(crate) fn go(&self) {\n        HERE\n    }\n}","HERE"),"Kit.go")
  assert.equal(at("func (s *Server) Run(a int) error {\n\tHERE\n}","HERE"),"Server.Run")
  assert.equal(at("public class Kit {\n    public static int go(int a) {\n        HERE\n    }\n}","HERE"),"Kit.go")
  assert.equal(at("public class Kit {\n    @Override\n    public Map<String, List<Integer>> go(int a) throws E {\n        HERE\n    }\n}","HERE"),"Kit.go")
  assert.equal(at("type Kit struct {\n\tHERE int\n}","HERE"),"Kit")
})

test("C#, PHP, Kotlin, Swift and Dart", () => {
  assert.equal(at("namespace N\n{\n    public class Kit : Base\n    {\n        public async Task<int> Go(int a,\n            int b)\n        {\n            if (a)\n            {\n                HERE\n            }\n        }\n    }\n}","HERE"),"N.Kit.Go")
  assert.equal(at("class Kit extends Base\n{\n    public function go(int $a): int\n    {\n        HERE\n    }\n}","HERE"),"Kit.go")
  assert.equal(at("class Kit {\n    suspend fun go(a: Int): Int {\n        HERE\n    }\n}","HERE"),"Kit.go")
  assert.equal(at("struct Kit {\n    mutating func go(a: Int) -> Int {\n        HERE\n    }\n}","HERE"),"Kit.go")
  assert.equal(at("class Kit {\n  Future<int> go(int a) async {\n    HERE\n  }\n}","HERE"),"Kit.go")
  assert.equal(at("run(\n  [\n    first(1),\n    {\n      HERE\n    }\n  ]\n)","HERE"),undefined)
})

test("notes come only from search hits that match the file", () => {
  const root = mkdtempSync(path.join(tmpdir(),"enclosing-"))
  try {
    writeFileSync(path.join(root,"a.py"),"import use\nclass A:\n    def one(self):\n        use(1)\n        use(2)\n\ndef two():\n    use(3)\n")
    const all = "a.py:1:import use\na.py:4:        use(1)\na.py:5:        use(2)\na.py:8:    use(3)\n"
    const note = "Enclosing definitions, read from these files:\na.py: 4,5 in A.one; 8 in two"
    assert.equal(enclosingNote(root,"grep -rn use .",all),note)
    assert.equal(enclosingNote(root,"grep -n use a.py",all.replaceAll("a.py:","")),note)
    assert.equal(enclosingNote(root,"bin/agent find use .","@ a.py\n4:use(1)\n5:use(2)\n8:use(3)\n"),note)
    assert.equal(enclosingNote(root,"cat list",all),"")
    assert.equal(enclosingNote(root,"grep -rn use .","a.py:4:        use(9)\na.py:99:x\ngone.py:1:use\n"),"")
    assert.equal(enclosingNote(root,"grep -rn use .",("a.py:4:        use(1)\n").repeat(31)),note.replace(/: .*$/,": 4 in A.one"))
    assert.equal(enclosingNote(root,"bin/agent find use; grep -rn use .","@ ./a.py\n4:use(1)\n5:use(2)\n8:use(3)\n"+all),note)
    const many = Array.from({length:31},(_,i)=>`a.py:${i+1}:x`).join("\n")
    assert.equal(enclosingNote(root,"grep -rn use .",many+"\n"+all),"")
    assert.equal(enclosingNote(root,undefined,all),"")
  } finally {
    rmSync(root,{recursive:true})
  }
})
