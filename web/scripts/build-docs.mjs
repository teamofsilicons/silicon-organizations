import { readFile, readdir, mkdir, writeFile } from "node:fs/promises";
const directory=new URL("../../docs/",import.meta.url);
const docs={};
for(const file of await readdir(directory))if(file.endsWith(".md"))docs[file.replace(/\.md$/,"")]=await readFile(new URL(file,directory),"utf8");
await mkdir(new URL("../lib/generated/",import.meta.url),{recursive:true});
await writeFile(new URL("../lib/generated/docs.json",import.meta.url),JSON.stringify(docs));
