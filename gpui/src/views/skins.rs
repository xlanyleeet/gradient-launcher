//! Скіни: поточний, збережені, свій файл і плащі.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Launcher, Page, control, heading, icon, spinner};
use crate::models::{Skin, SkinLibrary, SkinPreview};
use crate::theme::{TEXT, tone};

/// Що показує великий портрет.
#[derive(Clone, Default, PartialEq)]
enum Shown {
    #[default]
    Current,
    /// Щойно вибраний файл, ще не застосований.
    File(PathBuf),
    Saved(String),
}

#[derive(Default)]
pub struct Skins {
    current: Option<Result<SkinPreview, String>>,
    library: Option<Result<SkinLibrary, String>>,
    shown: Shown,
    file: Option<SkinPreview>,
    busy: bool,
    confirming: bool,
    /// Номер останнього читання: відповіді про попередній акаунт не потрібні.
    generation: u64,
}

impl Skins {
    fn saved(&self, key: &str) -> Option<&Skin> {
        let library = self.library.as_ref()?.as_ref().ok()?;
        library.skins.iter().find(|skin| skin.texture_key == key)
    }

    fn portrait(&self) -> Option<Arc<RenderImage>> {
        match &self.shown {
            Shown::Current => self.current.as_ref()?.as_ref().ok()?.preview.clone(),
            Shown::File(_) => self.file.as_ref()?.preview.clone(),
            Shown::Saved(key) => self.saved(key)?.preview.clone(),
        }
    }

    fn pictures(&self) -> Vec<Arc<RenderImage>> {
        let current = self.current.iter().flatten().map(|skin| &skin.preview);
        let library = self.library.iter().flatten().flat_map(|library| {
            let skins = library.skins.iter().map(|skin| &skin.preview);
            skins.chain(library.capes.iter().map(|cape| &cape.preview))
        });
        let file = self.file.iter().map(|skin| &skin.preview);
        current
            .chain(library)
            .chain(file)
            .flatten()
            .cloned()
            .collect()
    }
}

impl Launcher {
    pub(super) fn load_skins(&mut self, cx: &mut Context<Self>) {
        for picture in self.skins.pictures() {
            cx.drop_image(picture, None);
        }
        let generation = self.skins.generation + 1;
        self.skins = Skins {
            generation,
            ..Skins::default()
        };
        if self.accounts.is_empty() {
            return;
        }
        self.request(
            json!({ "method": "current_skin_preview" }),
            cx,
            move |this, reply, _| {
                if this.skins.generation == generation {
                    this.skins.current = Some(reply);
                }
            },
        );
        self.request(
            json!({ "method": "skin_library" }),
            cx,
            move |this, reply, _| {
                if this.skins.generation == generation {
                    this.skins.library = Some(reply);
                }
            },
        );
        cx.notify();
    }

    fn show_skin(&mut self, shown: Shown, cx: &mut Context<Self>) {
        self.skins.shown = shown;
        self.skins.confirming = false;
        cx.notify();
    }

    fn preview_file(
        &mut self,
        path: PathBuf,
        variant: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let request = json!({
            "method": "preview_skin", "path": path, "variant": variant.unwrap_or("classic"),
        });
        self.request::<SkinPreview>(request, cx, move |this, reply, cx| match reply {
            // Тонкі руки видно з самого файлу, тож модель підбираємо одразу.
            Ok(skin) if variant.is_none() && skin.slim_arms => {
                this.preview_file(path, Some("slim"), cx);
            }
            Ok(skin) => {
                let old = this.skins.file.replace(skin);
                if let Some(picture) = old.and_then(|skin| skin.preview) {
                    cx.drop_image(picture, None);
                }
                this.show_skin(Shown::File(path), cx);
            }
            Err(error) => this.show_error("Цей файл не схожий на скін.", error),
        });
    }

    /// Змінює скін чи плащ і перечитує все, що від цього залежить.
    fn change_skin(&mut self, request: Value, cx: &mut Context<Self>) {
        if self.skins.busy {
            return;
        }
        self.skins.busy = true;
        self.notice = None;
        self.request::<Value>(request, cx, |this, reply, cx| {
            this.skins.busy = false;
            match reply {
                Ok(_) => {
                    this.load_skins(cx);
                    this.refresh_accounts(cx);
                }
                Err(error) => this.show_error("Не вдалося змінити скін.", error),
            }
        });
        cx.notify();
    }

    pub(super) fn skins_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.accounts.is_empty() {
            return self.page(
                div()
                    .pt(px(8.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(18.))
                    .child(self.hint("Скін належить акаунту, а його ще немає."))
                    .child(
                        self.pill("skins-account")
                            .child("Додати акаунт")
                            .on_click(cx.listener(|this, _, _, cx| this.open(Page::Account, cx))),
                    ),
            );
        }
        self.page(
            div()
                .pt(px(18.))
                .flex()
                .items_start()
                .gap(px(44.))
                .child(self.portrait(cx))
                .child(self.wardrobe(cx)),
        )
    }

    fn portrait(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let skins = &self.skins;
        let failed = matches!(skins.current, Some(Err(_)));
        div()
            .w(px(250.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(14.))
            .child(
                div()
                    .w_full()
                    .h(px(364.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(16.))
                    .bg(tone(TEXT, 0.05))
                    .map(|this| match skins.portrait() {
                        Some(picture) => {
                            this.child(img(ImageSource::Render(picture)).w(px(164.)).h(px(328.)))
                        }
                        None if failed => this.child(icon("shirt", 40., self.palette().muted)),
                        None => this.child(spinner("skin-wait", 22., TEXT)),
                    }),
            )
            .child(self.portrait_actions(cx))
    }

    fn portrait_actions(&self, cx: &mut Context<Self>) -> Div {
        let skins = &self.skins;
        let column = div().flex().flex_col().items_start().gap(px(12.));
        if skins.busy {
            return column.child(
                self.still()
                    .child(spinner("skin-busy", 18., TEXT))
                    .child("Змінюю…"),
            );
        }
        let cancel = |label| {
            self.link("skin-cancel", label)
                .ml(px(-10.))
                .on_click(cx.listener(|this, _, _, cx| this.show_skin(Shown::Current, cx)))
        };
        match &skins.shown {
            Shown::Current => column
                .children(match &skins.current {
                    Some(Err(error)) => Some(
                        self.failure("Не вдалося показати поточний скін.", error)
                            .into_any_element(),
                    ),
                    _ => None,
                })
                .child(
                    self.pill("skin-file")
                        .child("Вибрати файл")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pick_path("Вибрати", false, cx, |this, path, cx| {
                                this.preview_file(path, None, cx);
                            });
                        })),
                )
                .child(
                    self.link("skin-reset", "Повернути стандартний")
                        .ml(px(-10.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.change_skin(json!({ "method": "reset_skin" }), cx);
                        })),
                ),
            Shown::File(path) => {
                let variant = match &skins.file {
                    Some(skin) if skin.variant == "slim" => "slim",
                    _ => "classic",
                };
                let models = [("classic", "Широкі руки"), ("slim", "Тонкі руки")];
                let upload = json!({ "method": "upload_skin", "path": path, "variant": variant });
                column
                    .child(div().flex().gap(px(8.)).children(models.map(|(id, label)| {
                        let path = path.clone();
                        self.choice(id, label, id == variant)
                            .px(px(12.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.preview_file(path.clone(), Some(id), cx);
                            }))
                    })))
                    .child(
                        self.pill("skin-upload")
                            .child("Надягти")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change_skin(upload.clone(), cx);
                            })),
                    )
                    .child(cancel("Скасувати"))
            }
            Shown::Saved(key) => {
                let Some(skin) = skins.saved(key) else {
                    return column;
                };
                let equip = json!({
                    "method": "equip_skin", "texture_key": key, "cape_id": skin.cape_id,
                });
                let removal = json!({ "method": "remove_skin", "texture_key": key });
                if skins.confirming {
                    return column
                        .child("Видалити цей скін назавжди?")
                        .child(self.pill("skin-remove-yes").child("Видалити").on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.change_skin(removal.clone(), cx);
                            }),
                        ))
                        .child(cancel("Скасувати"));
                }
                column
                    .child(if skin.is_equipped {
                        self.still()
                            .child(icon("check", 18., self.palette().accent))
                            .child("Надягнено")
                            .into_any_element()
                    } else {
                        self.pill("skin-equip")
                            .child("Надягти")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change_skin(equip.clone(), cx);
                            }))
                            .into_any_element()
                    })
                    .when(skin.is_removable(), |this| {
                        this.child(self.link("skin-remove", "Видалити").ml(px(-10.)).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.skins.confirming = true;
                                cx.notify();
                            }),
                        ))
                    })
                    .child(cancel("До поточного"))
            }
        }
    }

    fn wardrobe(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let column = div().flex_1().min_w_0().flex().flex_col().gap(px(14.));
        let library = match &self.skins.library {
            None => return column.child(self.hint("Читаю збережені скіни…")),
            Some(Err(error)) => {
                return column
                    .items_start()
                    .child(self.failure("Не вдалося отримати збережені скіни.", error))
                    .child(
                        self.link("skins-retry", "Спробувати ще раз")
                            .ml(px(-10.))
                            .on_click(cx.listener(|this, _, _, cx| this.load_skins(cx))),
                    );
            }
            Some(Ok(library)) => library,
        };
        let (own, standard): (Vec<_>, Vec<_>) =
            library.skins.iter().partition(|skin| !skin.is_default());
        column
            .child(self.hint(if library.online {
                "Скін зміниться в акаунті Minecraft, і його побачать усі."
            } else {
                "Акаунт локальний, тож скін зберігається лише на цьому комп’ютері."
            }))
            .child(heading("Збережені").pt(px(6.)))
            .map(|this| {
                if own.is_empty() {
                    this.child(self.hint("Тут будуть скіни, які ти вже надягав."))
                } else {
                    this.child(self.skin_shelf("own", own, cx))
                }
            })
            .when(!library.capes.is_empty(), |this| {
                this.child(heading("Плащі").pt(px(10.)))
                    .child(self.capes(library, cx))
            })
            .when(!standard.is_empty(), |this| {
                this.child(heading("Стандартні").pt(px(10.)))
                    .child(self.skin_shelf("standard", standard, cx))
            })
    }

    /// Комірка гардероба: картинка, а під нею позначка надягненого.
    fn hanger(
        &self,
        id: impl Into<ElementId>,
        label: String,
        picture: Option<Arc<RenderImage>>,
        size: (f32, f32),
        equipped: bool,
        selected: bool,
    ) -> Stateful<Div> {
        let accent = self.palette().accent;
        control(id)
            .aria_label(label)
            .relative()
            .w(px(size.0 + 28.))
            .h(px(size.1 + 24.))
            .justify_center()
            .rounded(px(12.))
            .map(|this| {
                if selected {
                    this.bg(tone(accent, 0.24))
                } else {
                    this.hover(|style| style.bg(tone(TEXT, 0.07)))
                }
            })
            .map(|this| match picture {
                Some(picture) => this.child(
                    img(ImageSource::Render(picture))
                        .w(px(size.0))
                        .h(px(size.1)),
                ),
                None => this.child(icon("shirt", 24., self.palette().muted)),
            })
            .when(equipped, |this| {
                this.child(
                    div()
                        .absolute()
                        .right(px(4.))
                        .bottom(px(4.))
                        .p(px(3.))
                        .rounded_full()
                        .bg(rgb(accent))
                        .child(icon("check", 13., self.palette().on_accent)),
                )
            })
    }

    fn skin_shelf(
        &self,
        shelf: &'static str,
        skins: Vec<&Skin>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div().flex().flex_wrap().gap(px(6.)).ml(px(-14.)).children(
            skins.into_iter().enumerate().map(|(index, skin)| {
                let shown = Shown::Saved(skin.texture_key.clone());
                let name = skin.name.clone().unwrap_or_else(|| "без назви".into());
                self.hanger(
                    (shelf, index),
                    format!("Показати скін {name}"),
                    skin.preview.clone(),
                    (64., 128.),
                    skin.is_equipped,
                    self.skins.shown == shown,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.show_skin(shown.clone(), cx);
                }))
            }),
        )
    }

    fn capes(&self, library: &SkinLibrary, cx: &mut Context<Self>) -> impl IntoElement {
        let wear = |id: Option<Uuid>| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                this.change_skin(json!({ "method": "equip_cape", "cape_id": id }), cx);
            })
        };
        let bare = !library.capes.iter().any(|cape| cape.is_equipped);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .ml(px(-14.))
            .children(library.capes.iter().enumerate().map(|(index, cape)| {
                self.hanger(
                    ("cape", index),
                    format!("Надягти плащ {}", cape.name),
                    cape.preview.clone(),
                    (60., 96.),
                    cape.is_equipped,
                    false,
                )
                .on_click(wear(Some(cape.id)))
            }))
            .child(
                self.choice("no-cape", "Без плаща", bare)
                    .ml(px(14.))
                    .on_click(wear(None)),
            )
    }
}
