import { parseBlocks, parseInline } from './markdown';

function Inline({ text }: { text: string }) {
  return (
    <>
      {parseInline(text).map((part, i) =>
        part.kind === 'bold' ? <strong key={i}>{part.text}</strong> : part.kind === 'code' ? <code key={i} dir="ltr">{part.text}</code> : <span key={i}>{part.text}</span>,
      )}
    </>
  );
}

/** يعرض رد النموذج منسقاً (عريض، كود، قوائم) دون HTML خام. */
export function RichText({ text }: { text: string }) {
  return (
    <span className="rich-text" dir="auto">
      {parseBlocks(text).map((block, i) => {
        if (block.kind === 'code') return <pre key={i} dir="ltr"><code>{block.text}</code></pre>;
        if (block.kind === 'list') {
          const items = block.items.map((item, j) => <li key={j}><Inline text={item} /></li>);
          return block.ordered ? <ol key={i}>{items}</ol> : <ul key={i}>{items}</ul>;
        }
        return <span key={i} className="rich-line"><Inline text={block.text} /></span>;
      })}
    </span>
  );
}
