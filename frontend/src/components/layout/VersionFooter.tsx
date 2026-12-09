import { config } from '../../config';

export function VersionFooter() {
  return (
      <footer className="mx-auto w-full max-w-[1280px] px-5 pb-6 md:px-8 lg:pl-[calc(2rem+8%)]">
        <p className="border-t border-rule pt-3 font-mono text-[15px] text-muted">
          Kaygaon Paper Mills · Gate to Bill · {config.isDemo ? 'prototype ' : ''}v0.6.4 · {typeof __KPMPL_BUILD_SHA__ === 'undefined' ? 'unknown' : __KPMPL_BUILD_SHA__} · {typeof __KPMPL_BUILD_TIME__ === 'undefined' ? 'unknown' : __KPMPL_BUILD_TIME__}
        </p>
      </footer>
  );
}
