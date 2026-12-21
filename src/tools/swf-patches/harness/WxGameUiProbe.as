package {
    import flash.display.*;
    import flash.events.*;
    import flash.net.URLRequest;
    import flash.system.*;
    import probe.external.ExternalInterface;

    public class WxGameUiProbe extends MovieClip {
        private var game:Loader;
        private var leaf:Loader;
        private var id:int;
        private var callbacks:Object;

        public function WxGameUiProbe() { addEventListener(Event.ENTER_FRAME, start); }
        private function start(e:Event):void {
            removeEventListener(Event.ENTER_FRAME,start);
            callbacks=ExternalInterface.callbacks;
            trace("empty",callbacks.onAolaThemeRead(),callbacks.onAolaOpenPanel("theme-settings"));
            trace("workshop missing",callbacks.onAolaWorkshopReady(),send('{"id":13,"cmd":"fixture","param":null}').reason);
            game=new Loader();
            addChild(game);
            game.contentLoaderInfo.addEventListener(Event.COMPLETE,ready);
            game.load(new URLRequest("control.swf"),new LoaderContext(false,new ApplicationDomain(ApplicationDomain.currentDomain)));
        }
        private function ready(e:Event):void {
            trace("child only",ApplicationDomain.currentDomain.hasDefinition("mmo.play.activity.helper.Panel_Helper"),
                  callbacks.onAolaThemeRead());
            trace("cleanup",Object(game.content).overlays,callbacks.onAolaClearOverlays(),Object(game.content).overlays);
            trace("settings",callbacks.onAolaOpenPanel("theme-settings"),Object(game.content).lastPanel);
            trace("summoner",callbacks.onAolaOpenPanel("summoner"),Object(game.content).lastPanel);
            trace("unknown",callbacks.onAolaOpenPanel("unknown"));
            trace("map",callbacks.onAolaNavigate("harbor","","",""),Object(game.content).currentMap);
            trace("activity",callbacks.onAolaNavigate("","activity/demo","mmo.Demo","tab_2"),Object(game.content).lastPanel);
            Object(game.content).fighting=true;
            trace("blocked",callbacks.onAolaNavigate("away","","",""),callbacks.onAolaNavigate("","x","y",""),Object(game.content).currentMap);
            trace("battle",JSON.parse(callbacks.onAolaThemeApply(10,1)).status,callbacks.onAolaOpenPanel("summoner"));
            Object(game.content).fighting=false;
            trace("after",JSON.parse(callbacks.onAolaThemeApply(10,1)).status,callbacks.onAolaThemeRead());
            trace("native",JSON.parse(callbacks.onAolaThemeApply(0,2)).status,callbacks.onAolaThemeRead());
            var socket:Object=Object(game.content).workshopSocket;
            trace("workshop disconnected",callbacks.onAolaWorkshopReady(),send('{"id":13,"cmd":"fixture","param":null}').reason,socket.calls);
            socket.isConnected=true;
            var accepted:Object=send('{"id":13,"cmd":"fixture","param":{"value":7,":ext_seq;":91}}');
            trace("workshop send",callbacks.onAolaWorkshopReady(),accepted.ok,socket.extension,socket.command,
                  socket.parameters.value,socket.parameters.hasOwnProperty(":ext_seq;"));
            trace("workshop null",send('{"id":14,"cmd":"fixture","param":null}').ok,
                  socket.parameters != null,socket.parameters.hasOwnProperty("value"));
            trace("workshop invalid",send("{").reason,send('{"id":1.5,"cmd":"fixture","param":null}').reason,
                  send('{"id":13,"cmd":"fixture","param":[]}').reason,socket.calls);
            socket.fail=true;
            trace("workshop failed",send('{"id":13,"cmd":"fixture","param":null}').reason,socket.calls);
            socket.fail=false;
            var pet:Object=Object(game.content).petClient;
            var initial:Object=JSON.parse(callbacks.onAolaLineupRead());
            trace("lineup auto",initial.stage,initial.current.ownerPlayerId,initial.current.pets.length,initial.activeSlot.slot,initial.activeSlot.name,pet.reads);
            var target:Object=JSON.parse(JSON.stringify(initial.current));
            target.pets=[{petId:333,raceId:1,name:"pet"},{petId:444,raceId:1,name:"pet"}];
            var swapped:Object=JSON.parse(callbacks.onAolaLineupRestore(JSON.stringify(target),"order"));
            trace("lineup order",swapped.stage,pet.ids.join(","),pet.singleReads,pet.writes);
            Object(game.content).fighting=true;
            trace("lineup battle",JSON.parse(callbacks.onAolaLineupRead()).stage);
            Object(game.content).fighting=false;
            next();
        }
        private function send(text:String):Object { return JSON.parse(callbacks.onAolaWorkshopSend(text)); }
        private function next():void {
            if (++id>10) return;
            leaf=new Loader();
            leaf.contentLoaderInfo.addEventListener(Event.COMPLETE,check);
            leaf.contentLoaderInfo.addEventListener(IOErrorEvent.IO_ERROR,function(e:Event):void {trace("leaf error",id);});
            leaf.load(new URLRequest("skin"+id+".swf"),new LoaderContext(false,new ApplicationDomain(ApplicationDomain.currentDomain)));
        }
        private function check(e:Event):void {
            var name:String="aola.theme.t"+id+".mmo.controlv2.controlbarskin.skin.Skin"+id;
            var cls:Class=leaf.contentLoaderInfo.applicationDomain.getDefinition(name) as Class;
            var view:MovieClip=new cls() as MovieClip;
            trace("leaf",id,view!=null,view.getChildByName("btnMap")!=null);
            leaf.unload();
            next();
        }
    }
}
package probe.external {
    public final class ExternalInterface {
        public static var callbacks:Object={};
        public static var available:Boolean=true;
        public static var allowed:Boolean=true;
        public static function addCallback(name:String,fn:Function):void {callbacks[name]=fn;}
        public static function call(name:String):* {return name=="aolaLineupEditingAllowed" && allowed;}
    }
}
