import { useEffect, useRef, useState } from "react";
import { ArrowLeft } from "lucide-react";
import { Link, useParams } from "react-router-dom";
import { api } from "./api";
import { Summary, TokenChart } from "./ProviderStatsPage";
import type { ApplicationStats } from "./types";

const number = (value: number) => new Intl.NumberFormat().format(value);

export default function ApplicationStatsPage() {
  const { id = "" } = useParams();
  const [stats, setStats] = useState<ApplicationStats>();
  const [error, setError] = useState("");
  const generation = useRef(0);
  useEffect(() => {
    const current = ++generation.current;
    setStats(undefined); setError("");
    api.applicationStats(id).then(value => { if (generation.current === current) setStats(value); })
      .catch(e => { if (generation.current === current) setError(String(e)); });
    return () => { generation.current++; };
  }, [id]);
  return <>
    <Link className="secondary stats-back" to="/applications"><ArrowLeft aria-hidden="true"/>Applications</Link>
    <header><div><h1>{stats ? `${stats.applicationName} statistics` : "Application statistics"}</h1><p>Provider usage recorded for this application</p></div></header>
    {error && <div className="error" role="alert">{error}</div>}
    {!stats && !error && <p role="status">Loading statistics…</p>}
    {stats && <>
      <Summary title="Overall usage" subtitle={`All retained request history · ${number(stats.historical.requests)} requests`} usage={stats.historical}/>
      <p className="usage-help">Only traffic through agenthub is counted. Pruned history is unavailable, and providers that omit usage report zero tokens. Provider details reflect the provider used when each request was recorded, even if this application's provider selection later changed.</p>
      <TokenChart buckets={stats.daily} daily/>
      <TokenChart buckets={stats.monthly}/>
      <section className="usage-summary application-provider-usage" aria-label="Usage by provider">
        <h2>Usage by provider</h2><p className="usage-help">All providers used by this application across retained history.</p>
        {stats.providers.length ? <div className="provider-usage-list">{stats.providers.map((provider, index) =>
          <Summary key={provider.providerId ?? `unavailable-${index}`} title={provider.providerName} subtitle={`${number(provider.requests)} requests · ${number(provider.totalTokens)} total tokens`} usage={provider}/>
        )}</div> : <div className="panel empty provider-usage-empty"><h3>No provider usage yet</h3><p>Provider details will appear after this application makes a request.</p></div>}
      </section>
    </>}
  </>;
}
