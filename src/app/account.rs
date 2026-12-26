//! La cuenta conectada: conectarla, ver lo que tiene y cambiarlo.
//!
//! Los cambios se piden al hilo de `account` y solo se ven en las listas cuando Google los
//! confirma.

use std::path::Path;

use super::*;
use crate::account::{Change, Client, Done, Job as AccountJob, LIKES, NEW_PROJECT, Reply as AccountReply};
use crate::model::Menu;
use crate::youtube::Mine;

/// Los pasos para conectar la cuenta, en orden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Project,
    File,
    Api,
    Consent,
    Waiting,
}

impl Step {
    pub fn text(self) -> &'static str {
        match self {
            Self::Project => {
                "1 de 4. Crea tu proyecto de Google: es gratis y solo se hace una vez. En la página que se abre, \
                 acepta las condiciones, continúa y descarga el archivo JSON de la última ventana. Google no lo \
                 vuelve a mostrar."
            }
            Self::File => {
                "2 de 4. Escribe dónde está ese archivo o arrástralo hasta aquí. Si está en Descargas, basta con \
                 pulsar Enter."
            }
            Self::Api => {
                "3 de 4. Activa YouTube Data API v3 en tu proyecto: en la página que se abre, pulsa «Habilitar»."
            }
            Self::Consent => {
                "4 de 4. Entra con tu cuenta de Google en el navegador y da permiso para YouTube. ytmusic-tui no ve \
                 tu contraseña, y puedes retirar el permiso cuando quieras."
            }
            Self::Waiting => "Esperando a que des permiso en el navegador…",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Project => "Enter: abrir la página · Tab: ya tengo el archivo · Esc: cancelar",
            Self::File => "Enter: seguir · Esc: cancelar",
            Self::Api => "Enter: abrir la página · Tab: ya está activada · Esc: cancelar",
            Self::Consent => "Enter: abrir el navegador · Esc: cancelar",
            Self::Waiting => "Esc: cancelar",
        }
    }
}

/// El cuadro para conectar la cuenta.
#[derive(Debug)]
pub struct Connect {
    pub step: Step,
    /// La ruta del archivo de Google.
    pub input: Input,
    client: Option<Client>,
}

/// Dónde se puede guardar una canción.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    New,
    NewInAccount,
    In(Playlist),
}

impl App {
    pub(super) fn connect_key(&mut self, mut connect: Connect, ev: &KeyEvent) {
        match (connect.step, ev.code) {
            (step, KeyCode::Esc) => {
                if step == Step::Waiting {
                    self.accounts.push(AccountJob::Cancel);
                }
                return;
            }
            (Step::Project, KeyCode::Enter | KeyCode::Tab) => {
                if ev.code == KeyCode::Enter {
                    self.links.push(NEW_PROJECT.into());
                }
                connect.input = Input::new(&self.downloaded().unwrap_or_default());
                connect.step = Step::File;
            }
            (Step::File, KeyCode::Enter) => {
                if connect.input.text.trim().is_empty() {
                    connect.input = Input::new(&self.downloaded().unwrap_or_default());
                }
                // Al arrastrar un archivo, la terminal puede escribirlo entre comillas.
                let path = connect.input.text.trim().trim_matches(['"', '\'']);
                if path.is_empty() {
                    self.notice = Some("No hay ningún client_secret….json en Descargas: escribe dónde está".into());
                } else {
                    match Client::read(Path::new(path)) {
                        Ok(client) => {
                            connect.client = Some(client);
                            connect.step = Step::Api;
                        }
                        Err(why) => self.notice = Some(why),
                    }
                }
            }
            (Step::File, _) => {
                connect.input.key(ev, MAX_PATH);
            }
            (Step::Api, KeyCode::Enter | KeyCode::Tab) => {
                if ev.code == KeyCode::Enter {
                    self.links.extend(connect.client.as_ref().map(Client::enable_page));
                }
                connect.step = Step::Consent;
            }
            (Step::Consent, KeyCode::Enter) => {
                self.accounts.extend(connect.client.clone().map(AccountJob::Login));
                connect.step = Step::Waiting;
            }
            _ => {}
        }
        self.dialog = Some(Dialog::Connect(connect));
    }

    fn downloaded(&self) -> Option<String> {
        Some(Client::find(self.downloads.as_deref()?)?.display().to_string())
    }

    /// Lo que hace una fila de menú.
    pub(super) fn menu(&mut self, menu: Menu) {
        match menu {
            Menu::NewPlaylist => {
                let account = matches!(self.view().mine(), Some(Mine::Playlists));
                self.ask_name(if account { Naming::NewInAccount } else { Naming::New }, None);
            }
            Menu::Links => self.open_links(Links::default(), ""),
            Menu::Connect => {
                let input = Input::default();
                self.dialog = Some(Dialog::Connect(Connect { step: Step::Project, input, client: None }));
            }
            Menu::Disconnect => {
                self.dialog = Some(Dialog::Confirm {
                    title: "Desconectar la cuenta",
                    question: "Se retira el permiso y se borra la sesión de este PC. Para volver a conectarla hará \
                               falta el archivo de Google. Lo que hay en tu cuenta no cambia."
                        .into(),
                    accept: "desconectar",
                    what: Confirmed::Disconnect,
                });
            }
            Menu::MyPlaylists => self.open_mine(menu.label(), Mine::Playlists),
            Menu::MySubscriptions => self.open_mine(menu.label(), Mine::Subscriptions),
        }
    }

    pub(super) fn open_mine(&mut self, title: &str, what: Mine) {
        self.push(View::new(title, Content::List(List::new(Request::mine(what)))));
        self.load();
    }

    /// Las filas de la cuenta en Your Library.
    pub(super) fn account_rows(&self) -> Vec<Item> {
        if !self.account {
            return vec![Item::Menu(Menu::Connect)];
        }
        let likes = Collection {
            kind: CollectionKind::Mine,
            id: LIKES.into(),
            title: "Me gusta en YouTube".into(),
            detail: "Solo la música".into(),
        };
        vec![
            Item::Collection(Arc::new(likes)),
            Item::Menu(Menu::MyPlaylists),
            Item::Menu(Menu::MySubscriptions),
            Item::Menu(Menu::Disconnect),
        ]
    }

    pub(super) fn disconnect(&mut self) {
        self.accounts.push(AccountJob::Logout);
        self.forget_account("Cuenta desconectada");
    }

    fn forget_account(&mut self, why: &str) {
        self.account = false;
        self.mine = None;
        self.notice = Some(why.into());
        self.refresh();
    }

    /// Las opciones al guardar una canción: las playlists del PC y las de la cuenta.
    pub fn choices(&self) -> Vec<Choice> {
        let pc = self.library.playlists().iter().map(|p| Choice::In(Playlist::Pc(p.id)));
        let account = self.mine.iter().flat_map(|list| &list.items).filter_map(|i| match i {
            Item::Collection(c) => Some(Choice::In(Playlist::Account(c.clone()))),
            _ => None,
        });
        let new = self.account.then_some(Choice::NewInAccount);
        [Choice::New].into_iter().chain(pc).chain(new).chain(account).collect()
    }

    /// Pide las playlists de la cuenta la primera vez que hacen falta para elegir una.
    pub(super) fn load_choices(&mut self) {
        if !self.account {
            return;
        }
        let list = self.mine.get_or_insert_with(|| List::new(Request::mine(Mine::Playlists)));
        if let Some(job) = list.next(&mut self.last_id) {
            self.accounts.push(AccountJob::Page(job));
        }
    }

    pub(super) fn ask(&mut self, change: Change) {
        self.accounts.push(AccountJob::Change(change));
        self.notice = Some("Guardando en tu cuenta…".into());
    }

    /// La playlist de la cuenta que está abierta, que viene de otra vista.
    pub(super) fn open_playlist(&self) -> Option<&Arc<Collection>> {
        let Some(Mine::Songs(id)) = self.view().mine() else { return None };
        self.views.iter().filter_map(View::items).flatten().find_map(|i| match i {
            Item::Collection(c) if c.kind == CollectionKind::Mine && c.id == *id => Some(c),
            _ => None,
        })
    }

    /// Atiende un aviso del hilo de la cuenta. Devuelve si hay algo que volver a dibujar.
    pub fn hear_account(&mut self, reply: AccountReply) -> bool {
        match reply {
            AccountReply::Page(reply) => return self.receive(reply),
            AccountReply::Expired => {
                self.forget_account("La sesión ha caducado: conecta tu cuenta otra vez en Your Library");
            }
            AccountReply::Login(Ok(unsaved)) => {
                self.account = true;
                if matches!(self.dialog, Some(Dialog::Connect(_))) {
                    self.dialog = None;
                }
                self.notice = Some(match unsaved {
                    None => "Cuenta conectada. Ya puedes borrar el archivo client_secret de Descargas".into(),
                    Some(why) => format!("Cuenta conectada solo hasta cerrar la aplicación: {why}"),
                });
                self.refresh();
            }
            AccountReply::Login(Err(e)) => {
                if let Some(Dialog::Connect(connect)) = &mut self.dialog {
                    connect.step = Step::Consent;
                }
                self.notice = Some(e.to_string());
            }
            AccountReply::Changed(change, Err(e)) => {
                self.notice = Some(match change {
                    Change::Like { track, .. } => {
                        format!("El me gusta de {} no ha llegado a tu cuenta: {e}", track.title)
                    }
                    _ => e.to_string(),
                });
            }
            AccountReply::Changed(change, Ok(done)) => self.apply(change, done),
        }
        true
    }

    /// Pone al día las listas abiertas con un cambio que ya está hecho en la cuenta.
    fn apply(&mut self, change: Change, done: Done) {
        let songs = |id: &str| Mine::Songs(id.into());
        self.notice = Some(match change {
            Change::Like { track, on } => {
                if !on {
                    self.edit(&songs(LIKES), |items| items.retain(|i| !is_track(i, &track)));
                }
                // El aviso salió al pulsar la tecla.
                return;
            }
            Change::Create { name, track } => {
                let Done::Created(id) = done else { return };
                let detail = if track.is_some() { "1 vídeo" } else { "0 vídeos" }.into();
                let made = Collection { kind: CollectionKind::Mine, id, title: name.clone(), detail };
                let made = Arc::new(made);
                self.edit(&Mine::Playlists, |items| items.insert(items.len().min(1), Item::Collection(made.clone())));
                format!("Playlist creada en tu cuenta: {name}")
            }
            Change::Rename { playlist, name } => {
                self.edit(&Mine::Playlists, |items| {
                    for item in items {
                        if let Item::Collection(c) = item
                            && c.id == playlist.id
                        {
                            let (id, detail) = (c.id.clone(), c.detail.clone());
                            *c = Arc::new(Collection { kind: CollectionKind::Mine, id, title: name.clone(), detail });
                        }
                    }
                });
                let open = songs(&playlist.id);
                self.views.iter_mut().filter(|v| v.mine() == Some(&open)).for_each(|v| v.title = own_title(&name));
                format!("La playlist se llama ahora {name}")
            }
            Change::Delete(playlist) => {
                self.edit(&Mine::Playlists, |items| {
                    items.retain(|i| !matches!(i, Item::Collection(c) if c.id == playlist.id));
                });
                let open = songs(&playlist.id);
                self.views.retain(|v| v.mine() != Some(&open));
                // Si solo quedaba esa vista, vuelve a la sección.
                self.refresh();
                format!("Playlist borrada de tu cuenta: {}", playlist.title)
            }
            Change::Add { playlist, track } if done == Done::Already => {
                format!("Ya estaba en {}: {}", playlist.title, track.title)
            }
            Change::Add { playlist, track } => {
                self.edit(&songs(&playlist.id), |items| items.push(Item::Track(track.clone())));
                format!("Añadida a {}: {}", playlist.title, track.title)
            }
            Change::Remove { playlist, track } => {
                self.edit(&songs(&playlist), |items| items.retain(|i| !is_track(i, &track)));
                format!("Quitada de la playlist: {}", track.title)
            }
        });
    }

    /// Cambia las filas de todas las listas que muestran `what`.
    fn edit(&mut self, what: &Mine, mut change: impl FnMut(&mut Vec<Item>)) {
        if let Some(list) = self.mine.as_mut().filter(|l| l.mine() == Some(what)) {
            change(&mut list.items);
        }
        for view in self.views.iter_mut().filter(|v| v.mine() == Some(what)) {
            if let Some(list) = view.list_mut() {
                change(&mut list.items);
            }
            view.clamp();
        }
    }
}

fn is_track(item: &Item, track: &Track) -> bool {
    matches!(item, Item::Track(t) if t.id == track.id)
}

impl List {
    fn mine(&self) -> Option<&Mine> {
        match &self.request {
            Request::Mine { what, .. } => Some(what),
            _ => None,
        }
    }
}

impl View {
    /// Lo que muestra de la cuenta, si es de la cuenta.
    pub(super) fn mine(&self) -> Option<&Mine> {
        self.list()?.mine()
    }
}
