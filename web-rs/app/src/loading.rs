//! Shared loading treatments. Callers own the request and decide when its data can be shown.

use leptos::prelude::*;

#[derive(Clone, Copy)]
pub(crate) enum Shape {
    List,
    Cards,
    Chart,
    Replay,
}

#[component]
pub(crate) fn ActivityMark(
    #[prop(default = false)] complete: bool,
    #[prop(default = true)] working: bool,
) -> impl IntoView {
    view! {
        <span class="activity-mark" class:complete=complete class:working=working && !complete aria-hidden="true">
            <i></i><i></i><i></i><i></i>
        </span>
    }
}

#[component]
pub(crate) fn ActivityText(label: String) -> impl IntoView {
    view! { <span class="ds-activity"><ActivityMark />{label}</span> }
}

#[component]
pub(crate) fn LoadingBlock(
    label: String,
    shape: Shape,
    #[prop(default = 4)] rows: usize,
    #[prop(default = true)] indicator: bool,
) -> impl IntoView {
    view! {
        <div class="ds-loading">
            {indicator.then(|| view! { <div role="status"><ActivityText label=label /></div> })}
            <div aria-hidden="true" aria-busy="true">
                {match shape {
                    Shape::List => view! {
                        <div class="ds-skeleton-list">
                            {(0..rows).map(|_| view! {
                                <div class="ds-skeleton-row">
                                    <i></i><span><i></i><i></i></span><i></i>
                                </div>
                            }).collect_view()}
                        </div>
                    }.into_any(),
                    Shape::Cards => view! {
                        <div class="ds-skeleton-cards">
                            <i></i><i></i><i></i>
                        </div>
                    }.into_any(),
                    Shape::Chart => view! { <div class="ds-skeleton-chart"><i></i></div> }.into_any(),
                    Shape::Replay => view! {
                        <div class="ds-skeleton-replay">
                            <div><i></i><i></i></div>
                            <div><i></i><i></i><i></i><i></i></div>
                        </div>
                    }.into_any(),
                }}
            </div>
        </div>
    }
}
