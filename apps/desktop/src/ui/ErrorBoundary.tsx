/**
 * حاجز أخطاء لكل صفحة: خطأ في صفحة واحدة يعرض بطاقة استعادة بدل إسقاط التطبيق كله (الشاشة السوداء).
 */

import { Component, type ReactNode } from 'react';

interface Props { children: ReactNode; title: string; retry: string; resetKey: string }
interface State { error: Error | null }

export class ErrorBoundary extends Component<Props, State> {
  override state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  override componentDidUpdate(prev: Props) {
    // الانتقال لصفحة أخرى يعيد المحاولة تلقائياً
    if (prev.resetKey !== this.props.resetKey && this.state.error) this.setState({ error: null });
  }

  override componentDidCatch(error: Error) {
    console.error('NETRON view crashed:', error);
  }

  override render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="page">
        <section className="panel danger view-error" role="alert">
          <div className="panel-body">
            <h3>{this.props.title}</h3>
            <code dir="ltr">{this.state.error.message}</code>
            <button className="btn" onClick={() => this.setState({ error: null })}>{this.props.retry}</button>
          </div>
        </section>
      </div>
    );
  }
}
