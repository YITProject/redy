export class DoubleRatchetSession {
  rootKey: Uint8Array | null = null;
  sendChainKey: Uint8Array | null = null;
  receiveChainKey: Uint8Array | null = null;
  sendRatchetKeyPair: CryptoKeyPair | null = null;
  receiveRatchetPublicKey: CryptoKey | null = null;
  sendMessageNumber: number = 0;
  receiveMessageNumber: number = 0;
  previousChainLength: number = 0;
  skippedKeys: Map<string, CryptoKey> = new Map();
  initialized: boolean = false;

  private async kdfRK(rkBytes: Uint8Array, dhOutBytes: Uint8Array): Promise<[Uint8Array, Uint8Array]> {
    const combined = new Uint8Array(rkBytes.length + dhOutBytes.length);
    combined.set(rkBytes, 0);
    combined.set(dhOutBytes, rkBytes.length);

    const hkdfKey = await crypto.subtle.importKey("raw", combined, "HKDF", false, ["deriveBits"]);

    const rootKeyBytes = await crypto.subtle.deriveBits(
      { name: "HKDF", hash: "SHA-256", salt: new Uint8Array(32), info: new TextEncoder().encode("RootKey") },
      hkdfKey,
      256,
    );
    const chainKeyBytes = await crypto.subtle.deriveBits(
      { name: "HKDF", hash: "SHA-256", salt: new Uint8Array(32), info: new TextEncoder().encode("ChainKey") },
      hkdfKey,
      256,
    );

    return [new Uint8Array(rootKeyBytes), new Uint8Array(chainKeyBytes)];
  }

  private async kdfCK(ckBytes: Uint8Array): Promise<[Uint8Array, CryptoKey]> {
    const hkdfKey = await crypto.subtle.importKey("raw", ckBytes, "HKDF", false, ["deriveBits"]);

    const nextCKBytes = await crypto.subtle.deriveBits(
      { name: "HKDF", hash: "SHA-256", salt: new Uint8Array(32), info: new TextEncoder().encode("NextChainKey") },
      hkdfKey,
      256,
    );
    const mkBytes = await crypto.subtle.deriveBits(
      { name: "HKDF", hash: "SHA-256", salt: new Uint8Array(32), info: new TextEncoder().encode("MessageKey") },
      hkdfKey,
      256,
    );

    const nextCK = new Uint8Array(nextCKBytes);
    const mk = await crypto.subtle.importKey("raw", mkBytes, "AES-GCM", true, ["encrypt", "decrypt"]);

    return [nextCK, mk];
  }

  private async dh(dhPrivate: CryptoKey, dhPublic: CryptoKey): Promise<ArrayBuffer> {
    return await crypto.subtle.deriveBits({ name: "ECDH", public: dhPublic }, dhPrivate, 256);
  }

  async initializeAsAlice(skBytes: Uint8Array, bobPublicKey: CryptoKey) {
    this.sendRatchetKeyPair = await crypto.subtle.generateKey({ name: "ECDH", namedCurve: "P-256" }, true, ["deriveBits"]);

    const dhOut = await this.dh(this.sendRatchetKeyPair.privateKey, bobPublicKey);
    const [rk, ck] = await this.kdfRK(new Uint8Array(skBytes), new Uint8Array(dhOut));

    this.rootKey = rk;
    this.sendChainKey = ck;
    this.receiveRatchetPublicKey = bobPublicKey;
    this.sendMessageNumber = 0;
    this.receiveMessageNumber = 0;
    this.previousChainLength = 0;
    this.initialized = true;
  }

  async initializeAsBob(skBytes: Uint8Array, bobKeyPair: CryptoKeyPair) {
    this.rootKey = new Uint8Array(skBytes);
    this.sendRatchetKeyPair = bobKeyPair;
    this.receiveChainKey = null;
    this.sendChainKey = null;
    this.receiveRatchetPublicKey = null;
    this.sendMessageNumber = 0;
    this.receiveMessageNumber = 0;
    this.previousChainLength = 0;
    this.initialized = true;
  }

  async encrypt(plaintext: string): Promise<{
    ciphertext: string;
    iv: string;
    pn: number;
    n: number;
    dh: string;
  }> {
    if (!this.sendChainKey) {
      throw new Error("发送链未初始化");
    }

    const [newSendCK, mk] = await this.kdfCK(this.sendChainKey);
    this.sendChainKey = newSendCK;
    const messageNumber = this.sendMessageNumber++;

    const iv = crypto.getRandomValues(new Uint8Array(12));
    const encoder = new TextEncoder();
    const data = encoder.encode(plaintext);

    const encrypted = await crypto.subtle.encrypt({ name: "AES-GCM", iv: iv }, mk, data);

    const dhPublicKey = await crypto.subtle.exportKey("jwk", this.sendRatchetKeyPair!.publicKey);

    return {
      ciphertext: btoa(String.fromCharCode(...new Uint8Array(encrypted))),
      iv: btoa(String.fromCharCode(...iv)),
      pn: this.previousChainLength,
      n: messageNumber,
      dh: JSON.stringify(dhPublicKey),
    };
  }

  private async skipMessageKeys(until: number) {
    if (this.receiveMessageNumber < until) {
      if (!this.receiveChainKey) {
        throw new Error("接收链未初始化");
      }

      while (this.receiveMessageNumber < until) {
        const [newReceiveCK, mk] = await this.kdfCK(this.receiveChainKey);
        this.receiveChainKey = newReceiveCK;

        const key = `${await this.pubKeyToString(this.receiveRatchetPublicKey!)}|${this.receiveMessageNumber}`;
        this.skippedKeys.set(key, mk);
        this.receiveMessageNumber++;
      }
    }
  }

  private async dhRatchet(dhPublic: CryptoKey) {
    this.previousChainLength = this.sendMessageNumber;
    this.sendMessageNumber = 0;
    this.receiveMessageNumber = 0;
    this.receiveRatchetPublicKey = dhPublic;

    const dhOut1 = await this.dh(this.sendRatchetKeyPair!.privateKey, dhPublic);
    const [rk1, ckr] = await this.kdfRK(this.rootKey!, new Uint8Array(dhOut1));
    this.rootKey = rk1;
    this.receiveChainKey = ckr;

    this.sendRatchetKeyPair = await crypto.subtle.generateKey({ name: "ECDH", namedCurve: "P-256" }, true, ["deriveBits"]);

    const dhOut2 = await this.dh(this.sendRatchetKeyPair.privateKey, dhPublic);
    const [rk2, cks] = await this.kdfRK(this.rootKey, new Uint8Array(dhOut2));
    this.rootKey = rk2;
    this.sendChainKey = cks;
  }

  private async pubKeyToString(pubKey: CryptoKey): Promise<string> {
    const jwk = await crypto.subtle.exportKey("jwk", pubKey);
    return `${jwk.x}|${jwk.y}`;
  }

  private async trySkippedKeys(header: { ciphertext: string; iv: string; dh: string; n: number }): Promise<string | null> {
    const dhPublic = await crypto.subtle.importKey("jwk", JSON.parse(header.dh), { name: "ECDH", namedCurve: "P-256" }, true, []);

    const key = `${await this.pubKeyToString(dhPublic)}|${header.n}`;
    if (this.skippedKeys.has(key)) {
      const mk = this.skippedKeys.get(key)!;
      this.skippedKeys.delete(key);

      try {
        const iv = new Uint8Array(
          atob(header.iv)
            .split("")
            .map((c) => c.charCodeAt(0)),
        );
        const ciphertext = new Uint8Array(
          atob(header.ciphertext)
            .split("")
            .map((c) => c.charCodeAt(0)),
        );

        const decrypted = await crypto.subtle.decrypt({ name: "AES-GCM", iv: iv }, mk, ciphertext);

        return new TextDecoder().decode(decrypted);
      } catch (e) {
        console.error(`跳过的密钥解密失败:`, e);
      }
    }
    return null;
  }

  async decrypt(header: { ciphertext: string; iv: string; pn: number; n: number; dh: string }): Promise<string> {
    const skippedResult = await this.trySkippedKeys(header);
    if (skippedResult) {
      return skippedResult;
    }

    const dhPublic = await crypto.subtle.importKey("jwk", JSON.parse(header.dh), { name: "ECDH", namedCurve: "P-256" }, true, []);

    if (
      !this.receiveRatchetPublicKey ||
      (await this.pubKeyToString(dhPublic)) !== (await this.pubKeyToString(this.receiveRatchetPublicKey))
    ) {
      await this.skipMessageKeys(header.pn);
      await this.dhRatchet(dhPublic);
    }

    await this.skipMessageKeys(header.n);

    if (!this.receiveChainKey) {
      throw new Error("接收链未初始化");
    }

    const [newReceiveCK, mk] = await this.kdfCK(this.receiveChainKey);
    this.receiveChainKey = newReceiveCK;
    this.receiveMessageNumber++;

    try {
      const iv = new Uint8Array(
        atob(header.iv)
          .split("")
          .map((c) => c.charCodeAt(0)),
      );
      const ciphertext = new Uint8Array(
        atob(header.ciphertext)
          .split("")
          .map((c) => c.charCodeAt(0)),
      );

      const decrypted = await crypto.subtle.decrypt({ name: "AES-GCM", iv: iv }, mk, ciphertext);

      return new TextDecoder().decode(decrypted);
    } catch (e) {
      console.error(`解密失败:`, e);
      return "[解密失败]";
    }
  }

  async exportState(): Promise<any> {
    const state: any = {
      rootKey: this.rootKey ? Array.from(this.rootKey) : null,
      sendChainKey: this.sendChainKey ? Array.from(this.sendChainKey) : null,
      receiveChainKey: this.receiveChainKey ? Array.from(this.receiveChainKey) : null,
      sendRatchetPriv: this.sendRatchetKeyPair ? await crypto.subtle.exportKey("jwk", this.sendRatchetKeyPair.privateKey) : null,
      sendRatchetPub: this.sendRatchetKeyPair ? await crypto.subtle.exportKey("jwk", this.sendRatchetKeyPair.publicKey) : null,
      receiveRatchetPub: this.receiveRatchetPublicKey ? await crypto.subtle.exportKey("jwk", this.receiveRatchetPublicKey) : null,
      sendMessageNumber: this.sendMessageNumber,
      receiveMessageNumber: this.receiveMessageNumber,
      previousChainLength: this.previousChainLength,
      skippedKeys: [],
    };

    for (const [key, mk] of this.skippedKeys) {
      const mkBytes = await crypto.subtle.exportKey("raw", mk);
      state.skippedKeys.push({ key, mk: Array.from(new Uint8Array(mkBytes)) });
    }

    return state;
  }

  async importState(state: any) {
    if (state.rootKey) {
      this.rootKey = new Uint8Array(state.rootKey);
    }
    if (state.sendChainKey) {
      this.sendChainKey = new Uint8Array(state.sendChainKey);
    }
    if (state.receiveChainKey) {
      this.receiveChainKey = new Uint8Array(state.receiveChainKey);
    }
    if (state.sendRatchetPriv && state.sendRatchetPub) {
      this.sendRatchetKeyPair = {
        privateKey: await crypto.subtle.importKey("jwk", state.sendRatchetPriv, { name: "ECDH", namedCurve: "P-256" }, true, [
          "deriveBits",
        ]),
        publicKey: await crypto.subtle.importKey("jwk", state.sendRatchetPub, { name: "ECDH", namedCurve: "P-256" }, true, []),
      };
    }
    if (state.receiveRatchetPub) {
      this.receiveRatchetPublicKey = await crypto.subtle.importKey(
        "jwk",
        state.receiveRatchetPub,
        { name: "ECDH", namedCurve: "P-256" },
        true,
        [],
      );
    }
    this.sendMessageNumber = state.sendMessageNumber || 0;
    this.receiveMessageNumber = state.receiveMessageNumber || 0;
    this.previousChainLength = state.previousChainLength || 0;

    this.skippedKeys = new Map();
    if (state.skippedKeys) {
      for (const { key, mk } of state.skippedKeys) {
        const mkKey = await crypto.subtle.importKey("raw", new Uint8Array(mk), "AES-GCM", true, ["encrypt", "decrypt"]);
        this.skippedKeys.set(key, mkKey);
      }
    }
    this.initialized = true;
  }
}
