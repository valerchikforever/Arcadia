// Verify Tauri's prehashed minisign signatures and the signed version before publishing.
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const assert = require('node:assert/strict');
const { version } = require('../package.json');
const config = require('../src-tauri/tauri.conf.json');
const decode = s => Buffer.from(s, 'base64');
const pub = decode(decode(config.plugins.updater.pubkey).toString().split('\n')[1]);
const key = crypto.createPublicKey({
  key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), pub.subarray(10)]),
  format: 'der', type: 'spki'
});
function verify(data, signature, expectedVersion) {
  const [,encoded,comment,global] = decode(signature).toString().split(/\r?\n/);
  const packet = decode(encoded);
  assert.equal(packet.subarray(0,2).toString(), 'ED');
  assert.ok(packet.subarray(2,10).equals(pub.subarray(2,10)));
  const sig = packet.subarray(10);
  const digest = crypto.createHash('blake2b512').update(data).digest();
  assert.ok(crypto.verify(null,digest,key,sig), 'Invalid package signature');
  assert.ok(comment.startsWith('trusted comment: '));
  const trusted = comment.slice('trusted comment: '.length);
  assert.ok(crypto.verify(null,Buffer.concat([sig,Buffer.from(trusted)]),key,decode(global)), 'Invalid signed comment');
  assert.ok(trusted.split('\t').includes('version:' + expectedVersion), 'Wrong signed version');
}
module.exports = verify;
if (require.main === module) {
  const dir = process.argv[2];
  assert.equal(config.version,version);
  assert.equal(process.env.TAG,'v'+version);
  const platforms = {};
  const sums = [];
  for (const [platform,name] of Object.entries({
    'windows-x86_64': 'Arcadia-Setup-'+version+'.exe',
    'linux-x86_64-appimage': 'Arcadia-'+version+'-x86_64.AppImage',
    'linux-x86_64-deb': 'arcadia_'+version+'_amd64.deb',
    'linux-x86_64-rpm': 'arcadia-'+version+'-1.x86_64.rpm',
    portable: 'Arcadia-Portable-'+version+'.zip',
  })) {
    const file = path.join(dir,name);
    const signature = fs.readFileSync(file+'.sig','utf8').trim();
    const data = fs.readFileSync(file);
    verify(data, signature, version);
    sums.push(crypto.createHash('sha256').update(data).digest('hex')+'  '+name);
    if(platform !== 'portable') platforms[platform] = {
      url:'https://github.com/valerchikforever/Arcadia/releases/download/v'+version+'/'+name, signature
    };
  }
  fs.writeFileSync(path.join(dir,'SHA256SUMS'),sums.join('\n')+'\n');
  fs.writeFileSync(path.join(dir,'latest.json'),JSON.stringify({version,platforms},null,2));
}
