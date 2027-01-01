// Reading files for the engine.

/** Same limit as in the engine, checked before reading the file. */
export const LARGEST = 50 * 1024 * 1024;

export const content = (file: File) =>
  new Promise<string>((done, failed) => {
    const r = new FileReader();
    r.onload = () => done(String(r.result).split(",", 2)[1] ?? "");
    r.onerror = () => failed(r.error);
    r.readAsDataURL(file);
  });

/** Maximum number of files per drop. */
export const MOST = 20;
